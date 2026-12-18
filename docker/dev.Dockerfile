FROM ubuntu:24.04

RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential ca-certificates curl fish git zsh \
    && rm -rf /var/lib/apt/lists/*

# Non-root, so file-permission tests behave as they do for a real user.
ARG UID=1000
RUN userdel -r ubuntu 2>/dev/null || true \
    && useradd --create-home --uid "${UID}" dev \
    && mkdir -p /work/target /home/dev/.cargo/registry \
    && chown -R dev:dev /work /home/dev/.cargo
# Named volumes mounted on those two paths inherit the dev ownership.
USER dev

ENV PATH=/home/dev/.cargo/bin:${PATH}
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --component clippy,rustfmt

WORKDIR /work
