use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use language_servers::locked;
use serde_json::{Value, json};
use uml::PortError;

use crate::api::dto::frame::{CLOSE_TAB_HERE, Frame, JOIN_TAB, LEAVE_TAB, OPEN_TAB_HERE};
use crate::api::dto::machine::ShownMachine;
use crate::api::dto::protocol::LIST_WATCHES;
use crate::api::dto::shown::Shown;
use crate::domain::link::{
    Dialer, LinkStore, RemoteId, SavedMachine, SavedTab, StreamState, Wire, machine_name,
};
use crate::service::link::{Link, Opened};

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LONGEST_RETRY: Duration = Duration::from_secs(10);
const CONNECT_WAIT: Duration = Duration::from_secs(30);
const CONNECT_LOOK: Duration = Duration::from_millis(50);
const VERSIONS_PER_LINK: u64 = 1 << 32;

pub trait Publisher: Send + Sync {
    fn answer(&self, command: &str, arguments: &Value) -> Result<String, String>;
    fn tab(&self, id: &str) -> Option<Shown>;
    fn set_streamed(&self, id: &str, streamed: bool);
}

pub struct LinkPorts {
    pub store: Box<dyn LinkStore>,
    pub dialer: Box<dyn Dialer>,
    pub publisher: Box<dyn Publisher>,
}

struct Machine {
    target: String,
    problem: Option<String>,
    stopped: Arc<AtomicBool>,
}

struct RemoteTab {
    folder: String,
    branch: String,
    shown: Option<Shown>,
    stream: StreamState,
}

struct Inner {
    own_name: String,
    ports: LinkPorts,
    links: Mutex<Vec<Arc<Link>>>,
    machines: Mutex<IndexMap<String, Machine>>,
    tabs: Mutex<IndexMap<String, (RemoteId, RemoteTab)>>,
    serials: AtomicU64,
    pushes: Sender<()>,
    observer: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub struct Links {
    inner: Arc<Inner>,
}

fn id_argument(arguments: &Value) -> Result<&str, String> {
    arguments["id"]
        .as_str()
        .ok_or_else(|| "id is required".to_string())
}

fn text(error: PortError) -> String {
    error.0
}

impl RemoteTab {
    fn waiting(folder: String, branch: String) -> RemoteTab {
        RemoteTab {
            folder,
            branch,
            shown: None,
            stream: StreamState::Reconnecting,
        }
    }

    fn shown_as(&self, remote: &RemoteId) -> Shown {
        let last = self.shown.clone().unwrap_or_else(|| Shown {
            folder: self.folder.clone(),
            branch: self.branch.clone(),
            ..Shown::default()
        });
        Shown {
            id: remote.text(),
            building: last.building && self.stream == StreamState::Live,
            machine: Some(remote.machine.clone()),
            stream: Some(self.stream),
            ..last
        }
    }
}

impl Links {
    pub fn new(own_name: String, ports: LinkPorts, observer: Box<dyn Fn() + Send + Sync>) -> Links {
        let (pushes, asked) = channel();
        let links = Links {
            inner: Arc::new(Inner {
                own_name,
                ports,
                links: Mutex::new(Vec::new()),
                machines: Mutex::new(IndexMap::new()),
                tabs: Mutex::new(IndexMap::new()),
                serials: AtomicU64::new(1),
                pushes,
                observer,
            }),
        };
        let pushing = links.clone();
        std::thread::spawn(move || {
            while asked.recv().is_ok() {
                while asked.try_recv().is_ok() {}
                pushing.push_tabs();
            }
        });
        links
    }

    pub fn restore(&self) -> Result<(), PortError> {
        for tab in self.inner.ports.store.tabs()? {
            let waiting = RemoteTab::waiting(tab.folder, tab.branch);
            locked(&self.inner.tabs).insert(tab.remote.text(), (tab.remote, waiting));
        }
        for machine in self.inner.ports.store.machines()? {
            self.keep_dialing(machine);
        }
        Ok(())
    }

    pub fn publish(&self) {
        let _ = self.inner.pushes.send(());
    }

    fn observe(&self) {
        (self.inner.observer)();
    }

    fn push_tabs(&self) {
        let links = locked(&self.inner.links).clone();
        for link in links {
            for id in link.streamed_ids() {
                link.push(&id, self.inner.ports.publisher.tab(&id));
            }
        }
    }

    fn link_to(&self, machine: &str) -> Option<Arc<Link>> {
        locked(&self.inner.links)
            .iter()
            .find(|link| link.machine == machine && link.is_open())
            .cloned()
    }

    fn connected(&self, machine: &str) -> Result<Arc<Link>, String> {
        self.link_to(machine)
            .ok_or_else(|| format!("{machine} is not connected"))
    }

    fn update_streamed(&self, id: &str) {
        let streamed = !self.viewers(id).is_empty();
        self.inner.ports.publisher.set_streamed(id, streamed);
    }

    pub fn viewers(&self, id: &str) -> Vec<String> {
        locked(&self.inner.links)
            .iter()
            .filter(|link| link.streams(id))
            .map(|link| link.machine.clone())
            .collect()
    }

    fn keep_dialing(&self, machine: SavedMachine) {
        let stopped = Arc::new(AtomicBool::new(false));
        locked(&self.inner.machines).insert(
            machine.name.clone(),
            Machine {
                target: machine.target.clone(),
                problem: None,
                stopped: stopped.clone(),
            },
        );
        let links = self.clone();
        std::thread::spawn(move || {
            let mut retry = FIRST_RETRY;
            while !stopped.load(Ordering::SeqCst) {
                let started = Instant::now();
                let ended = links
                    .inner
                    .ports
                    .dialer
                    .dial(&machine.target)
                    .map_err(text)
                    .and_then(|wire| links.run(wire, Some((&machine.name, &stopped))));
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                if ended.is_ok() && started.elapsed() > LONGEST_RETRY {
                    retry = FIRST_RETRY;
                }
                links.set_problem(&machine.name, ended.err());
                std::thread::sleep(retry);
                retry = (retry * 2).min(LONGEST_RETRY);
            }
        });
    }

    fn set_problem(&self, name: &str, problem: Option<String>) {
        let changed = match locked(&self.inner.machines).get_mut(name) {
            Some(machine) if machine.problem != problem => {
                machine.problem = problem;
                true
            }
            _ => false,
        };
        if changed {
            self.observe();
        }
    }

    pub fn accept(&self, wire: Wire) {
        if let Err(problem) = self.run(wire, None) {
            eprintln!("obelus: a machine could not connect: {problem}");
        }
    }

    fn run(&self, wire: Wire, dialed: Option<(&str, &AtomicBool)>) -> Result<(), String> {
        let serial = self.inner.serials.fetch_add(1, Ordering::Relaxed);
        let Opened { link, frames } = Link::opened(
            wire,
            &self.inner.own_name,
            dialed.map(|(name, _)| name),
            serial,
        )?;
        self.add(&link);
        if let Some((name, stopped)) = dialed {
            self.set_problem(name, None);
            if stopped.load(Ordering::SeqCst) {
                link.close();
            }
        }
        for frame in frames {
            self.handle(&link, frame);
        }
        self.remove(&link);
        Ok(())
    }

    fn add(&self, link: &Arc<Link>) {
        let replaced: Vec<Arc<Link>> = {
            let mut links = locked(&self.inner.links);
            let replaced = links
                .iter()
                .filter(|other| other.machine == link.machine && other.dialed == link.dialed)
                .cloned()
                .collect();
            links.push(link.clone());
            replaced
        };
        for other in replaced {
            other.close();
        }
        self.join_tabs_of(&link.machine);
        self.observe();
    }

    fn remove(&self, link: &Arc<Link>) {
        link.close();
        locked(&self.inner.links).retain(|other| other.serial != link.serial);
        for id in link.streamed_ids() {
            self.update_streamed(&id);
        }
        if self.link_to(&link.machine).is_some() {
            self.join_tabs_of(&link.machine);
        } else {
            for (remote, tab) in locked(&self.inner.tabs).values_mut() {
                if remote.machine == link.machine && tab.stream == StreamState::Live {
                    tab.stream = StreamState::Reconnecting;
                }
            }
        }
        self.observe();
    }

    fn join_tabs_of(&self, machine: &str) {
        let waiting: Vec<RemoteId> = locked(&self.inner.tabs)
            .values()
            .filter(|(remote, tab)| remote.machine == machine && tab.stream != StreamState::Ended)
            .map(|(remote, _)| remote.clone())
            .collect();
        for remote in waiting {
            let links = self.clone();
            std::thread::spawn(move || {
                let Some(link) = links.link_to(&remote.machine) else {
                    return;
                };
                let joined = link.call(JOIN_TAB, json!({ "id": remote.id }));
                if joined.is_err() && link.is_open() {
                    links.end(&remote);
                }
            });
        }
    }

    fn handle(&self, link: &Arc<Link>, frame: Frame) {
        match frame {
            Frame::Call {
                id,
                command,
                arguments,
            } => {
                let links = self.clone();
                let link = link.clone();
                std::thread::spawn(move || {
                    link.reply(id, links.answer_peer(&link, &command, &arguments));
                });
            }
            Frame::Reply { id, ok, text } => {
                link.answered(id, if ok { Ok(text) } else { Err(text) });
            }
            Frame::Tab { tab } => self.show(link, *tab),
            Frame::Ended { id } => self.end(&RemoteId {
                machine: link.machine.clone(),
                id,
            }),
            Frame::Hello { .. } | Frame::Beat => {}
        }
    }

    fn answer_peer(
        &self,
        link: &Arc<Link>,
        command: &str,
        arguments: &Value,
    ) -> Result<String, String> {
        let publisher = &self.inner.ports.publisher;
        let theirs = |id: &str| RemoteId {
            machine: link.machine.clone(),
            id: id.to_string(),
        };
        match command {
            JOIN_TAB => {
                let id = id_argument(arguments)?;
                if publisher.tab(id).is_none() {
                    return Err(format!("no watch has id {id}"));
                }
                link.start_streaming(id);
                self.update_streamed(id);
                self.publish();
                self.observe();
                Ok(String::new())
            }
            LEAVE_TAB => {
                let id = id_argument(arguments)?;
                link.stop_streaming(id);
                self.update_streamed(id);
                self.observe();
                Ok(String::new())
            }
            OPEN_TAB_HERE => self
                .subscribe(&theirs(id_argument(arguments)?))
                .map(|()| String::new()),
            CLOSE_TAB_HERE => self
                .unsubscribe(&theirs(id_argument(arguments)?))
                .map(|()| String::new()),
            _ => publisher.answer(command, arguments),
        }
    }

    fn show(&self, link: &Link, mut tab: Shown) {
        let remote = RemoteId {
            machine: link.machine.clone(),
            id: tab.id.clone(),
        };
        tab.version += link.serial * VERSIONS_PER_LINK;
        tab.mapped += link.serial * VERSIONS_PER_LINK;
        let renamed = {
            let mut tabs = locked(&self.inner.tabs);
            let Some((_, held)) = tabs.get_mut(&remote.text()) else {
                return;
            };
            let renamed = held.folder != tab.folder || held.branch != tab.branch;
            held.folder.clone_from(&tab.folder);
            held.branch.clone_from(&tab.branch);
            held.stream = StreamState::Live;
            let saved = renamed.then(|| SavedTab {
                remote,
                folder: tab.folder.clone(),
                branch: tab.branch.clone(),
            });
            held.shown = Some(tab);
            saved
        };
        if let Some(saved) = renamed
            && let Err(error) = self.inner.ports.store.save_tab(&saved)
        {
            eprintln!("obelus: {}", error.0);
        }
        self.observe();
    }

    fn end(&self, remote: &RemoteId) {
        if let Some((_, tab)) = locked(&self.inner.tabs).get_mut(&remote.text()) {
            tab.stream = StreamState::Ended;
        }
        let _ = self.inner.ports.store.remove_tab(remote);
        self.observe();
    }

    pub fn subscribe(&self, remote: &RemoteId) -> Result<(), String> {
        let link = self.connected(&remote.machine)?;
        let key = remote.text();
        let opened_now = {
            let mut tabs = locked(&self.inner.tabs);
            let open = tabs
                .get(&key)
                .is_some_and(|(_, tab)| tab.stream != StreamState::Ended);
            if !open {
                let waiting = RemoteTab::waiting(String::new(), String::new());
                tabs.insert(key.clone(), (remote.clone(), waiting));
            }
            !open
        };
        let joined = link.call(JOIN_TAB, json!({ "id": remote.id }));
        if joined.is_err() && opened_now {
            locked(&self.inner.tabs).shift_remove(&key);
        }
        self.observe();
        joined.map(|_| ())
    }

    pub fn unsubscribe(&self, remote: &RemoteId) -> Result<(), String> {
        locked(&self.inner.tabs)
            .shift_remove(&remote.text())
            .ok_or_else(|| format!("no tab has id {}", remote.text()))?;
        self.inner.ports.store.remove_tab(remote).map_err(text)?;
        self.observe();
        if let Some(link) = self.link_to(&remote.machine) {
            let _ = link.call(LEAVE_TAB, json!({ "id": remote.id }));
        }
        Ok(())
    }

    pub fn open_on(&self, viewer: &str, id: &str) -> Result<(), String> {
        self.connected(viewer)?
            .call(OPEN_TAB_HERE, json!({ "id": id }))
            .map(|_| ())
    }

    pub fn close_on(&self, viewer: &str, id: &str) -> Result<(), String> {
        self.connected(viewer)?
            .call(CLOSE_TAB_HERE, json!({ "id": id }))
            .map(|_| ())
    }

    pub fn ask(
        &self,
        remote: &RemoteId,
        command: &str,
        arguments: &Value,
    ) -> Result<String, String> {
        let mut arguments = arguments.clone();
        arguments["id"] = json!(remote.id);
        self.connected(&remote.machine)?.call(command, arguments)
    }

    pub fn tabs(&self) -> Vec<Shown> {
        locked(&self.inner.tabs)
            .values()
            .map(|(remote, tab)| tab.shown_as(remote))
            .collect()
    }

    pub fn watches_of(&self, machine: &str) -> Result<Vec<Shown>, String> {
        let listed = self.connected(machine)?.call(LIST_WATCHES, json!({}))?;
        let watches: Vec<Shown> =
            serde_json::from_str(&listed).map_err(|error| error.to_string())?;
        Ok(watches
            .into_iter()
            .map(|watch| Shown {
                id: RemoteId {
                    machine: machine.to_string(),
                    id: watch.id,
                }
                .text(),
                machine: Some(machine.to_string()),
                ..watch
            })
            .collect())
    }

    pub fn machines(&self) -> Vec<ShownMachine> {
        let mut shown: Vec<ShownMachine> = locked(&self.inner.machines)
            .iter()
            .map(|(name, machine)| ShownMachine {
                name: name.clone(),
                connected: false,
                problem: machine.problem.clone(),
            })
            .collect();
        for link in locked(&self.inner.links).iter() {
            if !shown.iter().any(|machine| machine.name == link.machine) {
                shown.push(ShownMachine {
                    name: link.machine.clone(),
                    connected: false,
                    problem: None,
                });
            }
        }
        for machine in &mut shown {
            machine.connected = self.link_to(&machine.name).is_some();
        }
        shown
    }

    pub fn connect(&self, target: &str) -> Result<String, String> {
        let name = machine_name(target)?;
        let known = locked(&self.inner.machines)
            .get(&name)
            .map(|machine| machine.target == target);
        if known == Some(true) && self.link_to(&name).is_some() {
            return Ok(name);
        }
        if known.is_some() {
            self.stop_dialing(&name);
        }
        let machine = SavedMachine {
            name: name.clone(),
            target: target.to_string(),
        };
        self.keep_dialing(machine.clone());
        let started = Instant::now();
        let problem = loop {
            if self.dialed_link(&name).is_some() {
                break None;
            }
            let problem = locked(&self.inner.machines)
                .get(&name)
                .and_then(|machine| machine.problem.clone());
            if problem.is_some() {
                break problem;
            }
            if started.elapsed() > CONNECT_WAIT {
                break Some(format!("{name} did not answer"));
            }
            std::thread::sleep(CONNECT_LOOK);
        };
        if let Some(problem) = problem {
            self.stop_dialing(&name);
            return Err(format!("could not connect to {name}: {problem}"));
        }
        self.inner
            .ports
            .store
            .save_machine(&machine)
            .map_err(text)?;
        self.observe();
        Ok(name)
    }

    fn dialed_link(&self, name: &str) -> Option<Arc<Link>> {
        locked(&self.inner.links)
            .iter()
            .find(|link| link.machine == name && link.dialed && link.is_open())
            .cloned()
    }

    fn stop_dialing(&self, name: &str) {
        if let Some(machine) = locked(&self.inner.machines).shift_remove(name) {
            machine.stopped.store(true, Ordering::SeqCst);
        }
        if let Some(link) = self.dialed_link(name) {
            link.close();
        }
    }

    pub fn disconnect(&self, name: &str) -> Result<(), String> {
        if !locked(&self.inner.machines).contains_key(name) {
            return Err(format!("{name} is not a machine that Obelus connects to"));
        }
        let open: Vec<RemoteId> = locked(&self.inner.tabs)
            .values()
            .filter(|(remote, _)| remote.machine == name)
            .map(|(remote, _)| remote.clone())
            .collect();
        for remote in open {
            self.unsubscribe(&remote)?;
        }
        self.inner.ports.store.remove_machine(name).map_err(text)?;
        self.stop_dialing(name);
        self.observe();
        Ok(())
    }
}
