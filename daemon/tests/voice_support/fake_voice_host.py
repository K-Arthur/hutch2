#!/usr/bin/env python3
"""Deterministic fake hutch-voice host for daemon integration tests.

Behaviour is read from <app-data>/voice/test_config.json so tests running in
parallel never share process-global state.
"""
import json
import os
import sys
import threading
import time
from pathlib import Path

LOCK = threading.Lock()


def emit(value):
    with LOCK:
        print(json.dumps(value), flush=True)


def parse_args(argv):
    args = {
        "app_data": None,
        "list_devices": False,
        "synthetic": False,
        "install_model": None,
        "source": None,
    }
    index = 0
    while index < len(argv):
        value = argv[index]
        if value == "--app-data" and index + 1 < len(argv):
            index += 1
            args["app_data"] = argv[index]
        elif value == "--list-devices":
            args["list_devices"] = True
        elif value == "--synthetic":
            args["synthetic"] = True
        elif value == "--install-model" and index + 1 < len(argv):
            index += 1
            args["install_model"] = argv[index]
        elif value == "--source" and index + 1 < len(argv):
            index += 1
            args["source"] = argv[index]
        index += 1
    return args


def load_config(app_data):
    if not app_data:
        return {}
    path = Path(app_data) / "voice" / "test_config.json"
    if path.is_file():
        return json.loads(path.read_text(encoding="utf-8"))
    return {}


def write_pid(app_data, config):
    if not app_data:
        return None
    name = config.get("pid_file")
    if not name:
        return None
    path = Path(app_data) / "voice" / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(str(os.getpid()), encoding="utf-8")
    return path


def main():
    args = parse_args(sys.argv[1:])
    app_data = args["app_data"]
    config = load_config(app_data)

    if args["list_devices"]:
        if "devices_error" in config:
            error = config["devices_error"]
            print(json.dumps({"error": {
                "code": error.get("code", "voice_device_unavailable"),
                "message": error.get("message", "no audio devices"),
            }}), flush=True)
            sys.exit(1)
        devices = config.get("devices", {
            "input": [{"id": "mic-1", "name": "Test Mic", "is_default": True}],
            "output": [{"id": "out-1", "name": "Test Speaker", "is_default": True}],
            "default_input": "mic-1",
            "default_output": "out-1",
        })
        print(json.dumps(devices), flush=True)
        return

    if args["install_model"]:
        events = config.get("install_events", [
            {"phase": "downloading", "bytes_done": 0, "bytes_total": 100},
            {"phase": "verifying", "bytes_done": 100, "bytes_total": 100},
            {"phase": "extracting", "bytes_done": 100, "bytes_total": 100},
            {"phase": "installed", "bytes_done": 100, "bytes_total": 100},
        ])
        for event in events:
            payload = {"model_id": args["install_model"]}
            payload.update(event)
            emit(payload)
            time.sleep(0.01)
        exit_code = int(config.get("install_exit", 0))
        if exit_code == 0 and app_data:
            engine = config.get("install_engine", "sherpa-onnx")
            marker_dir = Path(app_data) / "voice" / "models" / engine / args["install_model"]
            marker_dir.mkdir(parents=True, exist_ok=True)
            (marker_dir / "installed.json").write_text("{}", encoding="utf-8")
        sys.exit(exit_code)

    pid_path = write_pid(app_data, config)
    session_id = None
    current_epoch = 1

    def host_event(kind, epoch=None, **fields):
        emit({
            "v": 1,
            "session_id": session_id,
            "epoch": current_epoch if epoch is None else epoch,
            "type": kind,
            **fields,
        })

    def after(seconds, callback):
        thread = threading.Thread(
            target=lambda: (time.sleep(seconds), callback()), daemon=True)
        thread.start()

    def scripted_utterance(text):
        host_event("vad_speech_start", at_ms=1)
        words = text.split()
        if len(words) > 1:
            host_event("stt_partial", text=" ".join(words[:-1]), stability=0.5)
        host_event("vad_speech_end", at_ms=2, speech_ms=100)
        host_event("stt_final", text=text, confidence=0.9)

    def do_barge(utterance_id, cfg):
        nonlocal current_epoch
        current_epoch += 1
        host_event("barge_in", at_ms=30, speech_ms=256)
        host_event("cancelled", at_ms=31)
        if cfg.get("barge_utterance"):
            after(0.02, lambda: scripted_utterance(cfg["barge_utterance"]))

    emit({
        "v": 1,
        "session_id": None,
        "epoch": 0,
        "type": "ready",
        "engine_version": config.get("engine_version", "fake-1.0"),
        "engine": "fake",
        "audio_backend": "fake",
        "synthetic": True,
        "models": [],
    })
    first_frame_sent = set()
    exit_armed = False
    current_utterance = None
    try:
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            try:
                message = json.loads(line)
            except Exception:
                continue
            kind = message.get("type")
            if message.get("session_id"):
                session_id = message["session_id"]
            current_epoch = message.get("epoch", current_epoch)
            if kind == "start_session":
                if "fail_start" in config:
                    error = config["fail_start"]
                    host_event(
                        "error",
                        code=error.get("code", "voice_device_unavailable"),
                        message=error.get("message", "start failed"),
                        recoverable=False,
                    )
                    continue
                host_event(
                    "session_started",
                    device_in=config.get("device_in", "synthetic-mic"),
                    device_out=config.get("device_out", "synthetic-speaker"),
                    sample_rate=48000,
                    mode=message.get("mode", "hands_free"),
                )
                if config.get("utterance") and not config.get("manual"):
                    delay = config.get("utterance_delay_ms", 20) / 1000.0
                    after(delay, lambda: scripted_utterance(config["utterance"]))
            elif kind == "speak_start":
                current_utterance = message.get("utterance_id")
            elif kind == "speak_text":
                utterance_id = current_utterance or session_id
                if config.get("first_frame_on_text") and utterance_id not in first_frame_sent:
                    first_frame_sent.add(utterance_id)
                    host_event("tts_started", utterance_id=utterance_id, chunk_index=0)
                    host_event("audio_first_frame", utterance_id=utterance_id, at_ms=5)
                    if config.get("barge_after_ms") is not None:
                        delay = config["barge_after_ms"] / 1000.0
                        after(delay, lambda: do_barge(utterance_id, config))
                if config.get("exit_after_text_ms") is not None and not exit_armed:
                    exit_armed = True
                    delay = config["exit_after_text_ms"] / 1000.0
                    after(delay, lambda: os._exit(0))
            elif kind == "speak_end":
                utterance_id = message.get("utterance_id") or current_utterance or session_id
                if utterance_id not in first_frame_sent:
                    first_frame_sent.add(utterance_id)
                    host_event("tts_started", utterance_id=utterance_id, chunk_index=0)
                    host_event("audio_first_frame", utterance_id=utterance_id, at_ms=5)
                if config.get("playback_after_ms") is not None:
                    delay = config["playback_after_ms"] / 1000.0
                    after(delay, lambda: host_event("playback_finished", utterance_id=utterance_id, at_ms=50))
            elif kind == "interrupt":
                host_event("cancelled", at_ms=10)
            elif kind == "stop_session":
                break
    finally:
        if pid_path is not None:
            try:
                pid_path.unlink()
            except OSError:
                pass


if __name__ == "__main__":
    main()
