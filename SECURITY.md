# Security policy

Hutch runs on your machine and can act on your behalf, so security reports
matter and are taken seriously.

## Reporting a vulnerability

Please do not open a public issue for a security problem. Use GitHub's
private vulnerability reporting on this repository instead: open the
Security tab and choose "Report a vulnerability". That keeps the report
private until a fix is ready.

Include what you found, how to reproduce it, and which part of Hutch it
touches (daemon, policy, a client, or the contracts). You will get an
acknowledgement, and credit in the fix unless you would rather stay
anonymous.

## What counts as a security issue here

Anything that breaks one of Hutch's core promises, for example:

- A consequential action (sending, paying, deleting, signing) happening
  without the approval the policy layer requires.
- A private chat leaving content in storage, search, or a notification.
- A credential being written anywhere other than the OS keychain, or
  appearing in a log.
- A paired phone deciding an approval it should not be able to decide, or
  a removed phone still being able to decide one.

## Supported versions

Hutch has no public release yet. Security fixes land on the main branch.
