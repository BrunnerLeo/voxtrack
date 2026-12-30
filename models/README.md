# Offline model catalog

Each entry pins an exact SHA-256, byte count and immutable revision. The desktop only installs a selected entry or an explicitly chosen matching file. Speech weights are multilingual GGML Q5 models. Local import checks the contents, independent of the source filename.

Only the converted Light-ASD classifier is bundled, under the [upstream MIT license](../tools/light-asd/LICENSE). Install it from Models. See the [reproducible exporter](../tools/light-asd/README.md). OpenCV and Whisper files are downloaded separately. See [selection notes](../docs/dependencies.md) and licenses here.
