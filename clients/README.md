# clients

The desktop and mobile client shells. `clients/desktop/` is the Tauri app and
Lane B; it does not start before the contract pack in S1.2. Clients speak only
the versioned C1 client API and never call a provider, a tool, or daemon
internals directly.

Not here: daemon, policy, or contract code. This scaffold intentionally contains
no client code.
