# Light-ASD export

The converted graph uses the audiovisual classifier in [Liao et al., CVPR 2023](https://github.com/Junhua-Liao/Light-ASD), MIT. See LICENSE. The checkpoint uses the AVA active speaker dataset. The unused visual-only auxiliary loss is removed. Values are softmax scores, not calibrated identity probabilities.

For maintainers only, in a clean Python 3.12 virtual environment run `python -m pip install -r tools/light-asd/requirements.txt`, then `python tools/light-asd/export.py light-asd.onnx`. The exporter pins and checks the original files before importing them, uses weights-only loading and compares ONNX Runtime to PyTorch. Use `--cache PATH` for offline conversion with the pinned upstream tree.

The model consumes 100 frames of 13 MFCC coefficients and 25 synchronized 112×112 grayscale face crops over one second. It emits 25 per-frame speaking scores. Recheck the pinned digest and update the catalog deliberately when changing the toolchain.
