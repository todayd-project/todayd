# syntax=docker/dockerfile:1.7
# The model for search by meaning (docs/epics/done/search-by-meaning.md), beside
# the pod: llama.cpp's server with EmbeddingGemma-300m in it, so the pod's
# own image and deploys stay as they were. Built once, from this folder:
#   docker build -t todayd-embed pod/embed
# Another model is another file here and its profile in the pod
# (core/src/search/meaning.rs, PROFILES); llama.cpp's image and the model
# are pinned to what build step 1 checked.
FROM ghcr.io/ggml-org/llama.cpp:server-b12063@sha256:10a38e6cc91760ab157f0a0a8546218d35f4a314432a70298abfa3d096829ad7
ADD --checksum=sha256:b5ce9d77a3fc4b3b39ccb5643c36777911cc4eb46a66962eadfa3f5f60490d63 \
    https://huggingface.co/ggml-org/embeddinggemma-300M-GGUF/resolve/0f741b5a6585bd53aeb15cd1372c56f2a0f65e12/embeddinggemma-300M-Q8_0.gguf \
    /models/model.gguf
# Embeddings only, at the model's context (2,048 tokens, which the pod's
# chunks keep within); one request at a time on two threads, the VM's cores.
CMD ["--model", "/models/model.gguf", "--embeddings", "--ctx-size", "2048", "--ubatch-size", "2048", "--batch-size", "2048", "--parallel", "1", "--threads", "2"]
