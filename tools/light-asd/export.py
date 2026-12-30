"""Offline desktop needs no Python. Run this maintainer-only export with Python 3.12."""
import argparse
import hashlib
from pathlib import Path
import sys
import tempfile
import urllib.request

import numpy as np
import onnx
import onnxruntime as rt
import torch

REV = "ed38c232de5efe0261dbd68627c0ade7cdfe14eb"
FILES = {
    "model/Classifier.py": "21fdebc3c08ee3a386111719035f06461b29548b9b900eff3e17e4083f4377f8",
    "model/Encoder.py": "c4a85b8aa5eaab428f79836c5d9511a01ac45bfeb6dccc75e06c1e9eff25520c",
    "model/Model.py": "6094bfaab7d5a701e1580ee6ec89c7cfea2baacf62b3ceafff5558f31dd3fc8d",
    "weight/pretrain_AVA_CVPR.model": "d44bc3ea7baa8e0946fa3921311714a630ed8b90a1928fab0dbe30d918909317",
}
def fetch(root, cache):
    for name, digest in FILES.items():
        path = root / name
        path.parent.mkdir(exist_ok=True, parents=True)
        if cache:
            data = (cache / name).read_bytes()
        else:
            url = f"https://raw.githubusercontent.com/Junhua-Liao/Light-ASD/{REV}/{name}"
            with urllib.request.urlopen(url, timeout=120) as response:
                data = response.read()
        if hashlib.sha256(data).hexdigest() != digest:
            raise ValueError(f"{name} failed integrity check")
        path.write_bytes(data)

class Classifier(torch.nn.Module):
    def __init__(self, base):
        super().__init__()
        self.model = base
        self.lossAV = torch.nn.Module()
        self.lossAV.FC = torch.nn.Linear(128, 2)

    def forward(self, audio, video):
        av, _ = self.model(audio, video)
        return torch.softmax(self.lossAV.FC(av), dim=-1)[:, 1]

def export(root, out):
    sys.path.insert(0, str(root))
    from model.Model import ASD_Model
    torch.manual_seed(7)
    torch.set_num_threads(2)
    net = Classifier(ASD_Model()).eval()
    checkpoint = torch.load(root / "weight/pretrain_AVA_CVPR.model", map_location="cpu", weights_only=True)
    net.load_state_dict({k: v for k, v in checkpoint.items() if not k.startswith("lossV.")}, strict=True)
    a = torch.randn(1, 100, 13) * 10
    v = torch.rand(1, 25, 112, 112) * 255
    out.parent.mkdir(exist_ok=True, parents=True)
    with torch.inference_mode():
        # Upstream applies MaxPool3d to an unbatched rank-4 tensor. Its leading
        # kernel is 1, so a batched spatial MaxPool2d is exactly equivalent and
        # avoids an invalid rank-4 ONNX MaxPool with three dilations.
        import copy
        original = copy.deepcopy(net)
        for key in ["pool1", "pool2"]:
            setattr(net.model.audioEncoder, key, torch.nn.MaxPool2d((1, 3), (1, 2), (0, 1)))
        torch.onnx.export(net, (a, v), str(out), input_names=["audio", "video"],
                          output_names=["probability"], opset_version=17, dynamo=False)
        graph = onnx.load(out)
        graph.doc_string = f"Light-ASD, Copyright (c) 2023 Liao Junhua, MIT. AVA checkpoint at {REV}."
        onnx.checker.check_model(graph)
        onnx.save(graph, out)
        sess = rt.InferenceSession(str(out), providers=["CPUExecutionProvider"])
        for x, y in [(a, v), (a * 0, v), (a, v * 0), (a, v.flip(1))]:
            ref = original(x, y).numpy()
            actual = sess.run(None, {"audio": x.numpy(), "video": y.numpy()})[0]
            print("max absolute difference", float(np.abs(ref - actual).max()))
            np.testing.assert_allclose(actual, ref, rtol=2e-4, atol=2e-5)
    print(f"{out.name} {out.stat().st_size} {hashlib.sha256(out.read_bytes()).hexdigest()}")

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--cache", type=Path, help="Local copy of the exact source tree")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        fetch(Path(work), args.cache)
        export(Path(work), args.out)
