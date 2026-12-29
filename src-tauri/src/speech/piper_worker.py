import json
import struct
import sys

from piper import PiperVoice, SynthesisConfig

END_FRAME = 0
ERROR_FRAME = 0xFFFFFFFF


def flush_stdout() -> None:
    sys.stdout.buffer.flush()


def write_end_frame() -> None:
    sys.stdout.buffer.write(struct.pack("<I", END_FRAME))
    flush_stdout()


def write_error_frame(exc: Exception) -> None:
    # Send the exception type only: a message may echo the selected text.
    message = type(exc).__name__.encode("ascii", "replace")
    sys.stdout.buffer.write(struct.pack("<I", ERROR_FRAME))
    sys.stdout.buffer.write(struct.pack("<I", len(message)))
    sys.stdout.buffer.write(message)
    flush_stdout()


def main() -> int:
    if len(sys.argv) < 2:
        sys.stderr.write("Missing voice model path argument\n")
        return 1

    model_path = sys.argv[1]
    voice = PiperVoice.load(model_path)

    # Send sample rate and mono channel count once after the model is warm.
    sys.stdout.buffer.write(struct.pack("<II", int(voice.config.sample_rate), 1))
    flush_stdout()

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

            # Zero-length frame marks the end of the synthesized sentence.
            write_end_frame()
        except Exception as exc:
            # Never let one bad sentence kill the whole engine. Send an error
            # frame so the app reports failure instead of treating an empty
            # sentence as a successful read.
            try:
                write_error_frame(exc)
            except Exception:
                break

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
