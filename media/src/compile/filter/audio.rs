//! Audio filtergraph construction: clip mixing, ducking and loudness.

use crate::error::{EngineResult, invalid};
use crate::project::{Clip, Track};

use super::{Graph, GraphRequest, asset_path, file_input, ms, secs};

fn audio_clip_filter(clip: &Clip, vfr_sync: bool) -> String {
    let resample = if vfr_sync {
        "aresample=async=1000:first_pts=0:osr=48000"
    } else {
        "aresample=48000"
    };
    let mut chain =
        format!("asetpts=PTS-STARTPTS,{resample},aformat=sample_fmts=fltp:channel_layouts=stereo");
    let gain = clip.gain_db();
    if gain.abs() > 0.001 {
        chain.push_str(&format!(",volume={gain:.3}dB"));
    }
    if clip.timeline_in_us > 0 {
        chain.push_str(&format!(",adelay={}:all=1", ms(clip.timeline_in_us)));
    }
    chain
}

fn mix_labels(graph: &mut Graph, labels: &[String], prefix: &str) -> String {
    if labels.len() == 1 {
        return labels[0].clone();
    }
    let out = graph.label(prefix);
    let joined: String = labels.iter().map(|label| format!("[{label}]")).collect();
    graph.push(format!(
        "{joined}amix=inputs={}:duration=longest:normalize=0[{out}]",
        labels.len()
    ));
    out
}

pub(super) fn build_audio(
    graph: &mut Graph,
    request: &GraphRequest<'_>,
    base_inputs: &[(usize, Clip)],
) -> EngineResult<String> {
    let audio_tracks: Vec<&Track> = request
        .project
        .audio_tracks()
        .into_iter()
        .filter(|track| !track.clips.is_empty())
        .collect();
    let mixed = if audio_tracks.is_empty() {
        build_audio_from_video(graph, request, base_inputs)?
    } else {
        build_audio_tracks(graph, request, &audio_tracks)?
    };
    let out = graph.label("afinal");
    let mut post = format!(
        "[{mixed}]apad=whole_dur={},atrim=duration={},asetpts=PTS-STARTPTS",
        secs(request.total_us),
        secs(request.total_us)
    );
    if let Some(lufs) = request.loudnorm_lufs {
        post.push_str(&format!(
            ",loudnorm=I={lufs:.1}:TP=-1.5:LRA=11,aresample=48000"
        ));
    }
    post.push_str(&format!("[{out}]"));
    graph.push(post);
    Ok(out)
}

fn build_audio_from_video(
    graph: &mut Graph,
    request: &GraphRequest<'_>,
    base_inputs: &[(usize, Clip)],
) -> EngineResult<String> {
    let mut labels = Vec::new();
    for (index, clip) in base_inputs {
        let Some(asset) = request.project.assets.get(&clip.asset) else {
            continue;
        };
        if !asset.has_audio() {
            continue;
        }
        let label = graph.label("av");
        let vfr_sync = request.project.has_vfr_asset();
        graph.push(format!(
            "[{index}:a]{}[{label}]",
            audio_clip_filter(clip, vfr_sync)
        ));
        labels.push(label);
    }
    if labels.is_empty() {
        let index = graph.input(vec![
            "-f".to_string(),
            "lavfi".to_string(),
            "-t".to_string(),
            secs(request.total_us),
            "-i".to_string(),
            "anullsrc=channel_layout=stereo:sample_rate=48000".to_string(),
        ]);
        let label = graph.label("silent");
        graph.push(format!(
            "[{index}:a]atrim=duration={},asetpts=PTS-STARTPTS[{label}]",
            secs(request.total_us)
        ));
        return Ok(label);
    }
    Ok(mix_labels(graph, &labels, "amixv"))
}

fn build_audio_tracks(
    graph: &mut Graph,
    request: &GraphRequest<'_>,
    tracks: &[&Track],
) -> EngineResult<String> {
    let mut voice = Vec::new();
    let mut music = Vec::new();
    let mut entries = Vec::new();
    for track in tracks {
        let mut clips = track.clips.clone();
        clips.sort_by_key(|clip| clip.timeline_in_us);
        let mut clip_labels = Vec::new();
        for clip in &clips {
            let path = asset_path(request, clip)?;
            let index = graph.input(file_input(
                path,
                clip.source_in_us,
                clip.source_duration_us(),
            ));
            let label = graph.label("ac");
            let vfr_sync = request.project.has_vfr_asset();
            graph.push(format!(
                "[{index}:a]{}[{label}]",
                audio_clip_filter(clip, vfr_sync)
            ));
            clip_labels.push(label);
        }
        let track_label = mix_labels(graph, &clip_labels, "atrk");
        entries.push((
            track.role.as_deref() == Some("music"),
            track.duck,
            track_label,
        ));
    }
    let mut ducked_music = Vec::new();
    for (is_music, duck, label) in entries {
        if !is_music {
            voice.push(label);
        } else if duck {
            ducked_music.push(label);
        } else {
            music.push(label);
        }
    }
    if !ducked_music.is_empty() && !voice.is_empty() {
        let voice_mix = mix_labels(graph, &voice, "avoice");
        let mut all = music;
        apply_ducking(graph, &voice_mix, &ducked_music, &mut all);
        return Ok(mix_labels(graph, &all, "amixall"));
    }
    music.extend(ducked_music);
    music.extend(voice);
    if music.is_empty() {
        return Err(invalid("empty_timeline", "audio tracks contain no clips"));
    }
    Ok(mix_labels(graph, &music, "amixall"))
}

fn apply_ducking(
    graph: &mut Graph,
    voice_mix: &str,
    ducked_music: &[String],
    output: &mut Vec<String>,
) {
    let mut split_labels = vec!["voice_main".to_string()];
    for index in 0..ducked_music.len() {
        split_labels.push(format!("voice_sc{index}"));
    }
    let split_refs: String = split_labels
        .iter()
        .map(|label| format!("[{label}]"))
        .collect();
    graph.push(format!(
        "[{voice_mix}]asplit={}{split_refs}",
        split_labels.len()
    ));
    for (index, music) in ducked_music.iter().enumerate() {
        let label = format!("duck{index}");
        graph.push(format!(
            "[{music}][voice_sc{index}]sidechaincompress=threshold=0.05:ratio=8:attack=20:release=300[{label}]"
        ));
        output.push(label);
    }
    output.push("voice_main".to_string());
}
