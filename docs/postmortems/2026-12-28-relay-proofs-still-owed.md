# 2026-12-28: the relay merged, and its live proofs are still owed

## What happened

The push-only relay (S4.1) merged on December 22, 2026, with its full local gate passing. Two live proofs were recorded as owed at the time: a real push delivered to the Android phone through FCM, and a real push through APNs. As of December 28, 2026, neither has run. The FCM proof also waits on the key rotation recorded in the December 16 entry in this folder.

Nothing about this is hidden in the build record; the owed legs are written on the slice's own state-back. This entry exists because an owed proof that lives only in a state-back is easy to forget, and a push feature is exactly the kind of feature that can fail silently in the field: the sender logs success, the phone shows nothing, and a person misses the approval their assistant was waiting on.

## What it cost

Until the proofs run, the relay is built, not shipped. The launch cannot honestly include phone approvals away from the home network, and the MVP list carries the proofs as blockers rather than footnotes.

## What changed

- On December 28, 2026, the proof standard was tightened, following a lesson from another project's launch bugs: a push proof passes only on a delivery receipt seen on the phone itself, the notification visibly present on the device. A daemon or forwarder log line saying a push was sent is not proof, and a push that silently never arrives is a failed proof, recorded as failed, never retried quietly into a pass.
- The same delivery receipt rule was added to the two S3.5 live legs, which have the same shape: a biometric-confirmed approval and a cold lock-screen approve and deny, both still owed on the real phone.

## Status

Open. The proofs run when the rotated FCM key exists and the phone is in hand; both are maintainer steps, named on the board.
