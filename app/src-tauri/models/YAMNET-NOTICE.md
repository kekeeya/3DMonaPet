# YAMNet

`yamnet.onnx` is Google's YAMNet audio event classifier, trained on AudioSet,
used by music mode to tell music and singing from speech.

- Upstream model: `google/yamnet` version 1 (formerly `tfhub.dev/google/yamnet/1`),
  code in `tensorflow/models` → `research/audioset/yamnet`. Licensed under the
  Apache License 2.0 (see `YAMNET-LICENSE`).
- This file is the ONNX conversion published at
  https://huggingface.co/audiomagic/yamnet-onnx: the TensorFlow SavedModel
  converted with `tf2onnx` (opset 15); no weights were altered.
- The class names it scores against are AudioSet's ontology, by Google,
  under CC BY 4.0.

Mona uses it unchanged.
