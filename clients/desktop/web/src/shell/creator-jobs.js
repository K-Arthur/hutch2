const FINAL = new Set(["completed", "failed", "cancelled"]);

// Merge one job into the list. SSE events can arrive before the HTTP reply that
// created the job, so both paths go through here: a job id is listed once, and a
// finished job is never rolled back by an older reply.
export function upsertJob(jobs, job) {
  const list = Array.isArray(jobs) ? jobs : [];
  const index = list.findIndex((item) => item.job_id === job.job_id);
  if (index < 0) return [job, ...list];
  const current = list[index];
  const merged = FINAL.has(current.state) && !FINAL.has(job.state) ? current : { ...current, ...job };
  return list.map((item, i) => (i === index ? merged : item));
}
