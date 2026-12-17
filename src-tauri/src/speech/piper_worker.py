import json
import struct
import sys
import traceback

from piper import PiperVoice, SynthesisConfig


def write_end_frame() -> None:
    sys.stdout.buffer.write(struct.pack("<I", 0))
    sys.stdout.buffer.flush()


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
        # Read raw UTF-8 bytes: Windows piped stdin otherwise decodes with the
        # locale code page (cp1252), corrupting quotes/dashes into surrogates.
        line = sys.stdin.buffer.readline()
        if not line:
            break

        line = line.strip()
        if not line:
            continue

        try:
            req = json.loads(line)
            # espeak-ng rejects embedded NUL; treat it as a word separator.
            text = req.get("text", "").replace("\x00", " ")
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
            write_end_frame()
        except Exception:
            # Never let one bad sentence kill the whole engine. Report the
            # failure on stderr (the app logs it) and close this utterance so
            # the reader in the app does not hang.
            traceback.print_exc()
            try:
                write_end_frame()
            except Exception:
                break

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
