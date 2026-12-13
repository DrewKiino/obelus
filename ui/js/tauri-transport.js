export function tauriTransport({ core, event }) {
  return {
    call: (command, args = {}) => core.invoke("call", { command, argsJson: JSON.stringify(args) }),
    listen: (name, heard) => event.listen(name, (message) => heard(message.payload))
  };
}
