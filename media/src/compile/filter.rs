//! FFmpeg filtergraph construction for the non-destructive edit timeline.

mod audio;

use std::collections::BTreeMap;

use crate::error::{EngineResult, invalid};
use crate::project::{Clip, Project};

const FPS_FALLBACK: &str = "30/1";

pub struct GraphRequest<'a> {
    pub project: &'a Project,
    pub asset_paths: &'a BTreeMap<String, String>,
    pub width: u32,
    pub height: u32,
    pub total_us: u64,
    pub loudnorm_lufs: Option<f64>,
    pub burn_captions: bool,
    pub vaapi: bool,
}

pub struct GraphPlan {
    pub inputs: Vec<Vec<String>>,
    pub filter_complex: String,
    pub video_label: String,
    pub audio_label: String,
}

pub fn build_graph(request: &GraphRequest<'_>) -> EngineResult<GraphPlan> {
    let fps = fps_for(request.project);
    let mut graph = Graph::new();
    let (video_label, base_inputs) = build_video_base(&mut graph, request, &fps)?;
    let video_label = build_video_overlays(&mut graph, request, &fps, video_label)?;
    let video_label = if request.burn_captions {
        let label = graph.label("vf");
        graph.push(format!("[{video_label}]subtitles=captions.ass[{label}]"));
        label
    } else {
        video_label
    };
    let video_label = if request.vaapi {
        let label = graph.label("vhw");
        graph.push(format!("[{video_label}]format=nv12,hwupload[{label}]"));
        label
    } else {
        let label = graph.label("vf");
        graph.push(format!("[{video_label}]null[{label}]"));
        label
    };
    let audio_label = audio::build_audio(&mut graph, request, &base_inputs)?;
    let filter_complex = if graph.filters.is_empty() {
        String::new()
    } else {
        graph.filters.join(";")
    };
    Ok(GraphPlan {
        inputs: graph.inputs,
        filter_complex,
        video_label,
        audio_label,
    })
}

struct Graph {
    inputs: Vec<Vec<String>>,
    filters: Vec<String>,
    next_label: usize,
}

impl Graph {
    fn new() -> Self {
        Self {
            inputs: Vec::new(),
            filters: Vec::new(),
            next_label: 0,
        }
    }

    fn input(&mut self, args: Vec<String>) -> usize {
        let index = self.inputs.len();
        self.inputs.push(args);
        index
    }

    fn label(&mut self, prefix: &str) -> String {
        let label = format!("{prefix}{}", self.next_label);
        self.next_label += 1;
        label
    }

    fn push(&mut self, filter: String) {
        self.filters.push(filter);
    }
}

fn fps_for(project: &Project) -> String {
    let fps = project.canvas.fps.trim();
    if fps.is_empty() {
        FPS_FALLBACK.to_string()
    } else {
        fps.to_string()
    }
}

pub(super) fn secs(us: u64) -> String {
    format!("{:.6}", us as f64 / 1_000_000.0)
}

pub(super) fn ms(us: u64) -> u64 {
    us / 1_000
}

pub(super) fn file_input(path: &str, seek_us: u64, dur_us: u64) -> Vec<String> {
    vec![
        "-protocol_whitelist".to_string(),
        "file".to_string(),
        "-ss".to_string(),
        secs(seek_us),
        "-t".to_string(),
        secs(dur_us),
        "-i".to_string(),
        path.to_string(),
    ]
}

fn asset_path<'a>(request: &'a GraphRequest<'_>, clip: &Clip) -> EngineResult<&'a str> {
    request
        .asset_paths
        .get(&clip.asset)
        .map(String::as_str)
        .ok_or_else(|| {
            invalid(
                "source_missing",
                format!("asset {} is not resolved", clip.asset),
            )
        })
}

fn build_video_base(
    graph: &mut Graph,
    request: &GraphRequest<'_>,
    fps: &str,
) -> EngineResult<(String, Vec<(usize, Clip)>)> {
    let video_tracks = request.project.video_tracks();
    let Some((_, base)) = video_tracks.first() else {
        return Err(invalid("empty_timeline", "project has no video track"));
    };
    if base.clips.is_empty() {
        return Err(invalid("empty_timeline", "base video track has no clips"));
    }
    let mut clips: Vec<Clip> = base.clips.clone();
    clips.sort_by_key(|clip| clip.timeline_in_us);
    let mut segments: Vec<String> = Vec::new();
    let mut base_inputs = Vec::new();
    let mut cursor = 0u64;
    for clip in &clips {
        if clip.timeline_in_us > cursor {
            let gap = clip.timeline_in_us - cursor;
            let color = format!(
                "color=c=black:s={}x{}:r={fps}",
                request.width, request.height
            );
            let index = graph.input(vec![
                "-f".to_string(),
                "lavfi".to_string(),
                "-t".to_string(),
                secs(gap),
                "-i".to_string(),
                color,
            ]);
            let label = graph.label("vg");
            graph.push(format!("[{index}:v]setsar=1,format=yuv420p[{label}]"));
            segments.push(label);
            cursor = clip.timeline_in_us;
        }
        let path = asset_path(request, clip)?;
        let index = graph.input(file_input(
            path,
            clip.source_in_us,
            clip.source_duration_us(),
        ));
        let label = graph.label("vc");
        graph.push(format!(
            "[{index}:v]{}[{label}]",
            video_chain(clip, request, fps)
        ));
        segments.push(label);
        base_inputs.push((index, clip.clone()));
        cursor = cursor.max(clip.timeline_out_us());
    }
    let base_label = concat_labels(graph, &segments, "vbase", true);
    Ok((base_label, base_inputs))
}

/// Tonemap HDR phone footage (PQ/HLG, wide gamut) to SDR BT.709 `yuv420p`
/// before scaling so Instagram/TikTok receive an 8-bit compatible stream.
const HDR_TONEMAP: &str = "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p,";

fn tonemap_prefix(request: &GraphRequest<'_>, clip: &Clip) -> &'static str {
    match request.project.assets.get(&clip.asset) {
        Some(asset) if asset.hdr == Some(true) => HDR_TONEMAP,
        _ => "",
    }
}

fn video_chain(clip: &Clip, request: &GraphRequest<'_>, fps: &str) -> String {
    let width = request.width;
    let height = request.height;
    let tonemap = tonemap_prefix(request, clip);
    let (focus_x, focus_y) = clip.focus();
    let zoom = clip.zoom();
    let (scaled_w, scaled_h) = if zoom > 1.001 {
        (
            (((width as f64) * zoom).round() as u32).max(width)
                + ((((width as f64) * zoom).round() as u32) % 2),
            (((height as f64) * zoom).round() as u32).max(height)
                + ((((height as f64) * zoom).round() as u32) % 2),
        )
    } else {
        (width, height)
    };
    let x = format!("(iw-{width})*{focus_x:.6}");
    let y = format!("(ih-{height})*{focus_y:.6}");
    format!(
        "setpts=PTS-STARTPTS,fps={fps},{tonemap}scale={scaled_w}:{scaled_h}:force_original_aspect_ratio=increase,crop={width}:{height}:{x}:{y},setsar=1,format=yuv420p"
    )
}

fn build_video_overlays(
    graph: &mut Graph,
    request: &GraphRequest<'_>,
    fps: &str,
    mut current: String,
) -> EngineResult<String> {
    let tracks = request.project.video_tracks();
    for (index, (_, track)) in tracks.iter().enumerate() {
        if index == 0 {
            continue;
        }
        let mut clips = track.clips.clone();
        clips.sort_by_key(|clip| clip.timeline_in_us);
        for clip in &clips {
            let path = asset_path(request, clip)?;
            let input = graph.input(file_input(
                path,
                clip.source_in_us,
                clip.source_duration_us(),
            ));
            let prepared = graph.label("vo");
            let scale = overlay_scale(clip, request.width, request.height);
            let tonemap = tonemap_prefix(request, clip);
            graph.push(format!(
                "[{input}:v]setpts=PTS-STARTPTS,fps={fps},{tonemap}{scale},setsar=1,setpts=PTS+{}/TB[{prepared}]",
                secs(clip.timeline_in_us)
            ));
            let next = graph.label("vcom");
            let (x, y) = clip
                .overlay
                .as_ref()
                .map(|overlay| overlay.position())
                .unwrap_or((0, 0));
            graph.push(format!(
                "[{current}][{prepared}]overlay={x}:{y}:eof_action=pass:enable='between(t,{},{})'[{next}]",
                secs(clip.timeline_in_us),
                secs(clip.timeline_out_us())
            ));
            current = next;
        }
    }
    Ok(current)
}

fn overlay_scale(clip: &Clip, width: u32, height: u32) -> String {
    match clip
        .overlay
        .as_ref()
        .and_then(|overlay| overlay.width.zip(overlay.height))
    {
        Some((w, h)) => format!(
            "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"
        ),
        None => {
            let (fx, fy) = clip.focus();
            format!(
                "scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height}:(iw-{width})*{fx:.6}:(ih-{height})*{fy:.6}"
            )
        }
    }
}

fn concat_labels(graph: &mut Graph, segments: &[String], prefix: &str, video: bool) -> String {
    if segments.len() == 1 {
        return segments[0].clone();
    }
    let label = graph.label(prefix);
    let joined: String = segments
        .iter()
        .map(|segment| format!("[{segment}]"))
        .collect();
    let spec = if video {
        format!("{joined}concat=n={}:v=1:a=0[{label}]", segments.len())
    } else {
        format!("{joined}concat=n={}:v=0:a=1[{label}]", segments.len())
    };
    graph.push(spec);
    label
}
