// Silence removal for the Video Studio quick action.
//
// The daemon's `remove_silence` timeline op takes explicit intervals, so the UI
// detects them first with the daemon analyzer (ffmpeg silencedetect) and sends
// exactly what it found. Nothing is guessed on the client.

const KEEP_PAD_US = 80_000;

function normalise(silences) {
  return (Array.isArray(silences) ? silences : [])
    .map((s) => ({ start_us: Number(s?.start_us), end_us: Number(s?.end_us) }))
    .filter((s) => Number.isFinite(s.start_us) && Number.isFinite(s.end_us) && s.end_us > s.start_us);
}

function seconds(us) {
  return (us / 1_000_000).toFixed(1);
}

export async function planSilenceRemoval(api, path) {
  if (!path) throw new Error("Select a workspace video first.");
  const report = await api.mediaAnalyze({ path });
  const silences = normalise(report?.silences);
  if (!silences.length) {
    const noAudio = report?.probe && "audio" in report.probe && !report.probe.audio;
    return {
      op: null,
      message: noAudio
        ? "This video has no audio track, so there are no silences to remove."
        : "No silences found at the default threshold; the timeline is unchanged.",
    };
  }
  const total = silences.reduce((sum, s) => sum + (s.end_us - s.start_us), 0);
  const count = silences.length;
  return {
    op: { type: "remove_silence", silences, margin_us: KEEP_PAD_US },
    label: `Removed ${count} ${count === 1 ? "silence" : "silences"} (${seconds(total)} s)`,
  };
}
