"""Rewrite the signed INT8 weights of a quantised ONNX model as unsigned.

ONNX Runtime multiplies unsigned activations by signed weights with an
instruction that saturates on x86 processors without VNNI: such a model loses
accuracy silently there, and gives different results from one machine to
another. Shifting weights and zero points by 128 describes the same numbers and
uses the exact kernel everywhere.

Usage: python3 unsigned_weights.py IN.onnx OUT.onnx
"""

import sys

import numpy as np
import onnx
from onnx import numpy_helper


def main():
    model = onnx.load(sys.argv[1])
    graph = model.graph
    initializers = {i.name: i for i in graph.initializer}
    consumers = {}
    for node in graph.node:
        for name in node.input:
            consumers.setdefault(name, []).append(node)
    names = set()
    for node in graph.node:
        if node.op_type == "MatMulInteger" and node.input[1] in initializers:
            if initializers[node.input[1]].data_type == onnx.TensorProto.INT8:
                if len(node.input) < 4 or node.input[3] not in initializers:
                    raise SystemExit(f"{node.name}: weight zero point is not a constant")
                names |= {node.input[1], node.input[3]}
    for name in names:
        others = {n.op_type for n in consumers[name]} - {"MatMulInteger"}
        if others:
            raise SystemExit(f"{name} is also used by {others}")
        shifted = (numpy_helper.to_array(initializers[name]).astype(np.int16) + 128).astype(np.uint8)
        initializers[name].CopyFrom(numpy_helper.from_array(shifted, name))
    onnx.save(model, sys.argv[2])
    print(f"{len(names)} tensors converted")


if __name__ == "__main__":
    main()
