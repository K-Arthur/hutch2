# daemon

Hutch's local daemon core: the long-running service that supervises the
ZeroClaw daemon, owns run lifecycle and the transcript store, and serves the
versioned C1 client API. Product code lands here from S1.3 onward.

Not here: policy decisions (`policy/`), contract definitions (`contracts/`), or
any client UI (`clients/`).
