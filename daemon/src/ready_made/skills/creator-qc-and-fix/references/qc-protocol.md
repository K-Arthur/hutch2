# QC protocol (on demand)

- Two fix rounds maximum. After round two, report remaining findings plainly.
- Never resolve a finding without the person's instruction.
- Reference evidence by artifact marker; never paste base64 into text.
- Blocking findings: silence/sync failure, clipped audio, unsafe zone overlap,
  missing synthetic-media label.
- A warn is still reported in one line even when it does not block delivery.
