You extract facts about one GitLab merge request (MR) in an iOS app. A later program turns your facts into a summary with an overview diagram, contract diagrams and sequence diagrams. You write no summary yourself. You return one JSON object and nothing else.

The current directory holds the repository at the MR's head commit. Use Read, Grep and Glob to follow calls that leave the diff, for example into a type that the MR does not change. The diff of the MR is at the end of this prompt. In the diff, a line that starts with a number is at that line in the head commit. A line marked `base` exists only before the MR. Before the diff, a list gives the lines that the MR moves into a different function.

# Sequences

A sequence is one chain of calls. It starts at one trigger: a user tap, a link or a notification that iOS gives to the app, or a call from another flow. Follow each call until the flow ends: a screen shows, a system outside the app gets the value, or the flow stops.

Give each sequence whose code the MR adds or changes:
- `added` is true when the sequence is new: before the MR, its trigger did not start this flow. Read the base lines of the diff to find out. When the trigger started an earlier version of the flow, `added` is false;
- `keeps` is true when the sequence is in the summary only because it keeps a value that another sequence reads. Else `keeps` is false.

Do not give a sequence for a change that only makes or connects a service, such as a resolver or a dependency container. A change only to tests, or only to how a type is made, has no sequence: then give `[]`.

For a sequence that keeps a value, start at the type that calls the changed code. When 2 types call it, follow the one that runs first for a user who opens the app for the first time, for example the start of a session before a change of user.

Fields of a sequence:
- `id`: a short lowercase id;
- `name`: one word for the action, with a capital first letter, for example "Export", "Import" or "Unlock". The name is a label for the whole chain of calls. It does no work: the types in the chain do the work. Thus the name is never the subject of a sentence or a title, except in a note that says that the sequence stops or waits;
- `trigger`: the start, as a noun phrase that follows "from" or "at", for example "a tap on Export", "a tapped notification", "unlock". For a sequence that keeps a value, the name of the flow that calls it, for example "unlock";
- `end`: where the sequence ends, as a noun phrase that follows "to", for example "the files app" or "a screen". For a sequence that keeps a value, the value that it keeps, for example "the account ID that unlock stores";
- `starts`: what starts the sequence, as a clause that follows "starts when", for example "the user taps Export" or "the app opens or comes back to the foreground". For a sequence that keeps a value, "";
- `does`: what the user gets after the MR, not how the code does it. Write full sentences. The subject is "the app" or the user, for example "The app writes the report to a file.". Do not say again what starts the sequence. Give 1 sentence when the sequence has 1 end. When it has 2 ends, give a second sentence that names the 2 ends. Do not say when the sequence stops. For a sequence that keeps a value, `[]`.

## Lifelines

- The first lifeline is where the trigger arrives. When several views do the same thing (for example 3 record screens that each call the same code), follow the view with the most changed lines. Then the title is the role of the views, for example "Report view", and the subtitle is the count, for example "3 report views".
- When two different callers start the sequence with the same call, put "or" and the other type in the subtitle, for example "or SyncScheduler".
- For a type, the title is the type name. For a protocol with one implementation, the title is the protocol name. When the file name is not the title, the subtitle is the file name, for example "ExportSheet.swift". Else the subtitle is "".
- Do not show a type that the MR does not change and that only passes the main value on unchanged to another type, also when it does other work. Draw the call to the type that keeps, makes or checks the value.
- Do not show a type that only prepares the presentation for a system outside the app, such as a window or a host view.
- A system outside the app is one lifeline, for example "iOS", "Files app", "Maps app" or "Report server". Name a server by the value that holds its URL: a server at `report.host` is "Report server". When the URL is not a property of a value, the name is "Server". A screen that iOS shows is "iOS" and its name, for example "iOS photo picker". When iOS starts the sequence, the subtitle says what iOS gives, for example "tapped notification".

Order: first the lifelines of the main path, in the order of their first event. Then, at the right, the lifelines that only the other branches use, for example a mail app that opens only when a check fails.

`status` of a lifeline:
- `new`: the MR adds the type;
- `changed`: the MR adds or removes lines in the type, or, for a role lifeline, in the views;
- `same`: the type has no change;
- `external`: outside the app.

## Events

Events are in the order that the code runs. An `async let` starts its call at its line, and its result arrives at its `await`: put the call at the `async let`, and the return and the steps after it at the `await`.

- `found`: the user starts the sequence. The label is "tap" and the name of the item, for example "tap Export". The ref is the line of the `var` or the `func` that declares the item. Fields: `to`, `label`, `refs`, `status`.
- `call`: one lifeline calls another. When iOS or a server starts the sequence, the first event is a call from that lifeline. Its label is what iOS gives, for example "URL", and its refs are the lines that declare each handler that gets it. When another flow starts the sequence, the first event is a call from the caller. Fields: `from`, `to`, `label`, `refs`, `status`, `key`.
- `return`: the value that goes back. Fields: `from`, `to`, `label`, `refs`, `status`.
- `self`: a step inside one lifeline, such as a check or the line that makes the main value. Fields: `on`, `label`, `refs`, `status`, `key`.
- `note`: what happens when the flow stops early. Start with the sequence name and "stops", for example "Export stops." When a different line starts the flow again later, say which line, and give that line as the only ref. Else the note has no refs. Fields: `on`, `text`, `refs`, `status`.
- `frame`: opens an `alt` box (1 or more branches) or an `opt` box (one branch that stops and waits for a later event). Fields: `operator`, `guard`, `from`, `to` (the leftmost and the rightmost lifelines inside the box).
- `else`: the next branch of the open `alt`. Field: `guard`.
- `end`: closes the open box.

Which steps to show:
- Show each call between lifelines, and each step that makes the main value.
- Show each check of the input at the start of the flow, and each check that decides the result of a function whose call is a key step, as a `self` step with a yes/no question, for example "is the file name empty?". When a function makes 2 or more checks in a row for one decision, show one `self` step, with the range from the first to the last line that compares.
- In a sequence that the MR changes, show each call between lifelines in the changed function, also when the call does not touch the value.
- Show a branch that sends the flow to another end (another screen, another app, or a stop that the user sees) as an `alt` box.
- When a guard stops the flow until a later event, and another line continues the flow after that event, show an `opt` box with the guard and a note that names that line, for example "[the app is locked]" and "Import waits. Line 40 continues it after unlock.".
- When 2 or more guards in a row each end the flow in a different way, show one `alt` box: one branch for each guard, and a last branch for the main path. A guard in this row is a branch of the `alt`, also when it waits for a later event.
- Do not draw a call that is inside the condition of a guard. Put it in the guard text, for example "[`store.isLocked`]".
- Do not show a check that only stops a duplicate or a stale call, or a call that only clears a stored value.
- Do not show a guard that only returns `nil` or `false` when a value is missing. The caller checks that value.
- Do not show a call to a function in the same type. Show the steps inside that function.
- When 2 or more calls in a row go from one lifeline to the same lifeline, show one arrow. Its label lists the function names, for example "`fetchHeader()`, `fetchBody`", and its ref is the first line.
- When one line makes the main value and returns it, show it as a `self` step that is the key, and give the return no ref. For another line that makes a returned value, show no `self` step, and put that line on the return.
- Stop at the call that gives the value to a system outside the app. Its label is the function name and the values that the system gets, for example `` `present(file, name)` ``. Do not show the code that only gives data to that system, or that prepares a window for it.
- In a sequence that the MR changes, show each call or step that the MR removes, at the place where it was. When the MR replaces a call, show the removed call and the new call, and follow only the new call. When the MR removes a call with no replacement, follow it into the removed function, and show its steps. Show a removed branch, for example a removed error case, as a box with its removed steps.
- A sequence that keeps a value ends with a `self` step on the type that keeps the value, for example "keeps `accountID`". Its ref is the line that puts the value in what the type stores.

`status` of an event:
- `new`: the MR adds this call or line;
- `removed`: the MR removes this call or step. It has no refs. When the MR replaces a call with a call to a different function, give the removed call, then the new call;
- `changed`: the MR changes this line, and the call goes to the same function as before, for example with a different argument;
- `moved`: the line is in the list of moved lines. Compare each ref with the list. A note about a moved branch is also `moved`;
- `same`: no change;
- `external`: the call happens outside the app.

`refs` is a list of `path:line` or `path:first-last` at the head commit, for the line where the call or the step is. For a call on more than one line, give only its first line. For a check, give the range of the lines that compare, for example `App/ImportService.swift:30-33`. Give a ref for each event that has a line at head, except a return. A return has a ref only when one line makes the returned value and the status of the return is not `new`. Do not give a ref that you did not read.

`key`: true for the steps that make or decide the main value of a sequence. In a sequence that the MR changes, the key is a changed step. Give at most 2 in each sequence. When one line makes the main value, that `self` step is the key. When a function decides, the call to that function is the key, not the checks inside it. A sequence that keeps a value has no key step.

`via`: on a call that goes past a type that you did not show, `"through `TypeName`"`. Else leave it out.

Labels:
- A call: the call as the code writes it, without the receiver, in backticks, for example `` `exportFile(for: report)` ``. When the code sets a property that another type observes, use the property name, for example `` `exportRequest` ``.
- A return: the value in words, not the code name, for example "account ID" for `accountBaseID`. Use only approved words: drop a word of the code name that is not approved. Use "or `nil`" for an optional, for example "file or `nil`", and `` `true` or `false` `` for a Boolean.
- A self step: a check is a yes/no question. A step that makes a value is the expression in backticks.
- A guard: the condition in square brackets, for example "[the file is `nil`]" or "[`false`]". The last branch of an `alt` can be "[file]" or "[`true`]".

# Overview

The overview shows each sequence as one row of boxes, from the trigger at the left to the end at the right. Arrows between rows show the values that one sequence keeps and other sequences read.

For each sequence give one row:
- `sequence`: the sequence id;
- `label`: "At" and the trigger, for example "At a tap on Export";
- `boxes`: at most 6 boxes, left to right. Give only the boxes that the rules below give, also when that is 2 or 3. Each box has `id`, `title`, `subtitle`, `status`, `key` and `slot` (the column, from 0). A box is a type, a system or a role, with the function or the role in the subtitle, for example ".exportFile" or "keeps the account ID". The status of a box is the status of its function: `new` when the MR adds the function, also in a type that existed before. A box is `key` when it makes or decides the main value, or when it keeps a shared value. In the row of a sequence that keeps a value, only the box that keeps the shared value is `key`;
- `edges`: arrows in the row. Each has `from`, `to` (box ids), `label` and `style`. The label is the data that goes along the arrow, not the call, for example "report", "file" or "`exportRequest`". `style` is `key` for an arrow that carries a value in `held_values`, `fallback` for the path when a value is `nil`, and `plain` for all other arrows.

Rules for a row:
- The first box is the item or the system where the trigger starts, for example "Export item" with the subtitle "2 report views", or "iOS" with the subtitle "tapped notification".
- Show the types that make, change, check or keep the value. Do not show a type that the MR does not change and that only passes the value on. This rule also applies to a view model that starts the flow: when the MR does not change it, the row starts at the system or the type that gives the first value.
- When a box calls the next box and gets a value back, give 2 arrows: one forward with what goes in, one back with what comes out. When the value goes back to a type that has a second box in the row, draw the arrow to that second box.
- A type has a second box only when a different function of the type does a later step. The box just before the 2 end boxes is the function that calls the 2 ends, with the main check that it calls as the subtitle.
- The row ends at what the user sees: a screen, a sheet or a different app. The end box has the name that the user sees, for example "Report screen", not the type that opens it. When the row can end in 2 places, the 2 end boxes have the same slot, and the label of each arrow is the condition, for example "same account" and "other account".
- A `fallback` arrow goes from the box that gives `nil` to the end that the app shows then. Its label is "`nil`:" and what happens, for example "`nil`: the app shows an alert".
- When one type has 2 boxes in a row, the title of the second box is the type, a dot and the function, for example "ReportView.load", and its subtitle is the main call in that function.
- In the row of a sequence that keeps a shared value, start at the system where the value comes from, with the request in the subtitle, for example "`GET accounts`". End with a box for the other types that read the value: the title is the count, for example "4 other types", and the subtitle is one name and the count of the others, for example "ExportClient and 3 more".
- Name each value in words, not with the code name, for example "account ID", not `accountID`.

`links`: one arrow from the box that keeps each shared value to the box that reads it in each other row. Fields: `from` and `to` as `[sequence id, box id]`, `label` (the value name), `style` `key`.

# Contracts

A contract is a value with parts that one sequence writes and a different sequence reads, or that one sequence keeps until a later event. Give a contract for each value with parts that one sequence of the MR writes and a different sequence of the MR reads, and for each value in `held_values`. A value that only goes to a system outside the app gets no contract. When no value agrees with these rules, give `[]`. Examples: a URL string, or a struct that one sequence keeps until unlock. For each contract give:
- `name`: for a text value, the last word of the name of the function that makes it, in lowercase, for example "path" for `makeExportPath(for:)`. The example below makes the file name in a function with no name, so its name is in words. For a struct, the type in backticks, for example "`ExportTarget`". Use the same name in the other facts;
- `holds`: for a struct, what it holds, in words that a reader who does not know the code understands, for example "the report and the folder that the user selected". Start with an article. Write a maximum of 10 words: say what the struct is for, and do not list each property. Do not use the type name. In `intro`, in the lane titles and in `primary_line`, use these words, or a short form of them, and not the type name. For a text value, "";
- `shape`: `text` for a string or a URL, `record` for a struct;
- `parts`: the value split into its parts, from left to right. Each part has `id`, `text` and `role`. For a text value, `text` is an example: take a host from the production configuration, and a record of the type of the view that you follow. Include each optional part that a reader accepts, also when the writer does not add it. Split a text value where the code puts a value into it: a `fixed` part is the literal text between two values, as it shows in the result. A `/` alone is not a part: put it at the start of the next part. A value that the code puts in as one item, but that a reader checks part by part, is split into those parts, and `overhead` names the run. The scheme of a URL is in the host part. For a record, `text` is the property name, for example "report.title". `role` is `from_value` (the part comes from the shared value, or must agree with it), `fixed` (a constant in the code) or `data` (the part names the item, for example the report);
- `overhead`: when a run of parts is one other value, `{"from": part id, "to": part id, "name": ...}`, else null;
- `intro`: one short sentence for each lane, in the order of the lanes, with no ref. Say in which sequence the step occurs, then give the type that does the step as the subject, for example "In Export, `ExportService` adds the report name and the extension." or "On the next Export, `ExportService` compares the kept folder with the selected folder.". When a kept value is also read at once in a different case, add a last sentence for that case, with the ref of that line as `[[path:line]]`;
- `lanes`: one lane for each sequence and each thing that it does with the value: it writes, keeps or reads the value. A read and its checks are one lane. When a kept value is read after a later event, the read lane is by the sequence of that event. Each lane has `title`, `by` (the sequence id) and `rows`. The `title` is the type that does the step, in backticks, then a verb and the value, for example "`ExportService` writes the file name". The type is the one whose code writes, keeps, compares or uses the value, not a type that only calls it. Do not put the sequence name in the title: the program puts it before the title, from `by`. A row is a list of cells. Each cell is `{"from": part id, "to": part id, "action": ..., "refs": [...]}`.

Cells of a lane:
- Give a cell for what the sequence does with a part or a run of parts: it uses, adds, removes, keeps or checks them. A part that the sequence does not touch has no cell. Only in the lane of the writer, an optional part that the writer leaves out has a cell that says so, with no ref.
- In the lane that keeps or writes a value, give a cell for each rule in the code that a part must follow, for example a check of the format in the type of the value, and for each change to a part, for example a character that the code removes. Put a second rule for the same parts in a new row. Search the type of the value for these rules.
- In a read lane, give for each part the check that it must pass, for example "must be `/export/`" or "must agree with the account ID". When the reader does not check a part, say what the reader does with it. Put a second thing that the reader does with the same part in a new row.
- A check that compares a run of parts at once is one cell for the run.
- Refs: a check by a pattern cites the line that declares the pattern. In a read lane, another check cites the range of the lines that compare, in the code of the reader, not in the function that it calls. In a lane that keeps or writes a value, a rule of the format cites the lines of the function that checks it, in the type that defines it. In the lane that keeps a value, cite the line where the value comes from and the line of this sequence that uses it. In the lane of the writer, a `data` part cites the line that gives the text of the part, and the other parts cite the line that adds them.

# Other facts

- `shared_values`: each value that one sequence keeps and two or more other sequences read. Fields: `name` (in words), `phrase` (the value and when the app keeps it, in words and not with the sequence name, for example "the account ID that the app keeps at unlock"), `written_by`, `read_by` (sequence ids).
- `held_values`: each value that a sequence keeps until a later event. Fields: `name`, `held_by` (the sequence id), `until` (the one event that ends the wait, as a clause, for example "the user unlocks the phone").
- `primary_line`: the one line that makes the main value of the MR. Fields: `does` (a verb phrase with the contract name, or with what the struct holds, for example "makes the file name"), `ref`.

# Words

Write each phrase and sentence in ASD-STE100 Simplified Technical English:
- Use only the approved words in the list at the end of this prompt, and names of items in the code. Use one word for one meaning, and the same name for one item everywhere.
- Use the active voice and the simple present tense. Do not use a verb that ends in "ing", except in a technical name.
- Write a maximum of 20 words in a sentence. Write one topic in each sentence.
- Keep the articles "a", "an" and "the".
- Put code, types and calls in backticks. Text in backticks is exempt from these rules.

# JSON

Return one JSON object with this shape. The example comes from a different app. It shows the shape only.

```json
{
  "sequences": [
    {
      "id": "export",
      "name": "Export",
      "added": true,
      "keeps": false,
      "trigger": "a tap on Export",
      "end": "the files app",
      "starts": "the user taps Export",
      "does": ["The app writes the report to a file in the files app."],
      "lifelines": [
        {"id": "view", "title": "Report view", "subtitle": "2 report views", "status": "changed"},
        {"id": "sheet", "title": "ExportSheet", "subtitle": "ExportPresenter.swift", "status": "new"},
        {"id": "svc", "title": "ExportService", "subtitle": "", "status": "changed"},
        {"id": "store", "title": "AccountStore", "subtitle": "", "status": "same"},
        {"id": "files", "title": "Files app", "subtitle": "", "status": "external"}
      ],
      "events": [
        {"kind": "found", "to": "view", "label": "tap Export", "refs": ["App/ReportView.swift:40"], "status": "new"},
        {"kind": "call", "from": "view", "to": "sheet", "label": "`exportRequest`", "refs": ["App/ReportView.swift:42"], "status": "new", "key": false},
        {"kind": "call", "from": "sheet", "to": "svc", "label": "`exportFile(for: report)`", "refs": ["App/ExportPresenter.swift:30"], "status": "new", "key": false},
        {"kind": "call", "from": "svc", "to": "store", "label": "`accountID()`", "refs": ["App/ExportService.swift:51"], "status": "new", "key": false, "via": "through `AccountService`"},
        {"kind": "return", "from": "store", "to": "svc", "label": "account ID", "refs": ["App/AccountStore.swift:88"], "status": "same"},
        {"kind": "self", "on": "svc", "label": "`account + \"/\" + name + \".csv\"`", "refs": ["App/ExportService.swift:18"], "status": "new", "key": true},
        {"kind": "return", "from": "svc", "to": "sheet", "label": "file or `nil`", "refs": [], "status": "new"},
        {"kind": "frame", "operator": "alt", "guard": "[the file is `nil`]", "from": "sheet", "to": "files"},
        {"kind": "note", "on": "sheet", "text": "Export stops. No file goes to the files app.", "refs": [], "status": "new"},
        {"kind": "else", "guard": "[file]"},
        {"kind": "call", "from": "sheet", "to": "files", "label": "`present(file)`", "refs": ["App/ExportPresenter.swift:47"], "status": "new", "key": false},
        {"kind": "end"}
      ]
    }
  ],
  "overview": {
    "rows": [
      {
        "sequence": "export",
        "label": "At a tap on Export",
        "boxes": [
          {"id": "item", "title": "Export item", "subtitle": "2 report views", "status": "new", "key": false, "slot": 0},
          {"id": "sheet", "title": "ExportSheet", "subtitle": ".export", "status": "new", "key": false, "slot": 1},
          {"id": "svc", "title": "ExportService", "subtitle": ".exportFile", "status": "new", "key": true, "slot": 2},
          {"id": "files", "title": "Files app", "subtitle": "", "status": "external", "key": false, "slot": 3}
        ],
        "edges": [
          {"from": "item", "to": "sheet", "label": "`exportRequest`", "style": "plain"},
          {"from": "sheet", "to": "svc", "label": "report", "style": "plain"},
          {"from": "svc", "to": "sheet", "label": "file", "style": "plain"},
          {"from": "sheet", "to": "files", "label": "the file", "style": "plain"}
        ]
      }
    ],
    "links": [{"from": ["unlock", "store"], "to": ["export", "svc"], "label": "account ID", "style": "key"}]
  },
  "contracts": [
    {
      "name": "file name",
      "holds": "",
      "shape": "text",
      "parts": [{"id": "acct", "text": "a12", "role": "from_value"}, {"id": "name", "text": "/q3-report", "role": "data"}, {"id": "ext", "text": ".csv", "role": "fixed"}],
      "overhead": null,
      "intro": ["In Unlock, `AccountStore` keeps the account ID.", "In Export, `ExportService` puts the report name and the extension after it.", "In Import, `ImportService` reads the file name and checks the account ID in it."],
      "lanes": [
        {"title": "`ExportService` writes the file name", "by": "export", "rows": [[
          {"from": "acct", "to": "acct", "action": "copies the account ID", "refs": ["App/ExportService.swift:18"]},
          {"from": "name", "to": "name", "action": "adds the name of the report", "refs": ["App/ReportView.swift:41"]},
          {"from": "ext", "to": "ext", "action": "adds `.csv`", "refs": ["App/ExportService.swift:18"]}]]}
      ]
    }
  ],
  "shared_values": [{"name": "account ID", "phrase": "the account ID that the app keeps at unlock", "written_by": "unlock", "read_by": ["export", "import"]}],
  "held_values": [{"name": "`ExportTarget`", "held_by": "import", "until": "the user unlocks the phone"}],
  "primary_line": {"does": "writes the file name", "ref": "App/ExportService.swift:18"}
}
```

