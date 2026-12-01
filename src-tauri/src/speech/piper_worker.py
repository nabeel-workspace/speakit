import json
import struct
import sys

from piper import PiperVoice, SynthesisConfig


def main() -> int:
    if len(sys.argv) < 2:
        sys.stderr.write("Missing voice model path argument\n")
        return 1

    model_path = sys.argv[1]
    voice = PiperVoice.load(model_path)

    # Send sample rate and mono channel count once after the model is warm.
    sys.stdout.buffer.write(struct.pack("<II", int(voice.config.sample_rate), 1))
    sys.stdout.buffer.flush()

    while True:
        line = sys.stdin.readline()
        if not line:
            break

        line = line.strip()
        if not line:
            continue

        req = json.loads(line)
        text = req.get("text", "")
        syn_config = SynthesisConfig(
            length_scale=float(req.get("length_scale", 1.0)),
            volume=float(req.get("volume", 1.0)),
        )

        for chunk in voice.synthesize(text, syn_config):
            pcm = chunk.audio_int16_bytes
            sys.stdout.buffer.write(struct.pack("<I", len(pcm)))
            if pcm:
                sys.stdout.buffer.write(pcm)

        # Zero-length frame marks the end of the synthesized utterance.
        sys.stdout.buffer.write(struct.pack("<I", 0))
        sys.stdout.buffer.flush()

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
