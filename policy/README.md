# policy

The policy layer: the single decision point for proposed actions. It returns
allow, deny, or park-for-approval with the enumerated reason codes defined by
contract C2, and every state change passes through it.

Not here: provider calls, tool execution, daemon internals, or client UI.
