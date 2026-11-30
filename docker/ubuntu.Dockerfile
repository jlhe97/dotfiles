FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
    bash \
    bats \
    ca-certificates \
    git \
    rustc \
    cargo \
    notmuch \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /dotfiles
COPY . .

CMD ["bats", "tests/"]
