# UPS monitor: build and run helpers.  `make help` lists targets.
unexport CDPATH

NUT_HOST   ?= nut-host
NUT_PORT   ?= 3493
LISTEN     ?= 127.0.0.1:8421
TARGET_DIR := $(or $(shell cargo metadata --manifest-path ./backend/Cargo.toml --format-version 1 --no-deps 2>/dev/null | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p'),$(CURDIR)/backend/target)
BIN        := $(TARGET_DIR)/release/nups
CONF_DIR   ?= $(HOME)/.config/nups
DATA_DIR   ?= $(HOME)/.local/share/nups
UNIT_DIR   ?= $(HOME)/.config/systemd/user

.PHONY: install enable token help build web backend test run run-mock tunnel

help:
	@echo "build      build web UI and release backend"
	@echo "test       backend unit tests + web typecheck/build"
	@echo "run-mock   run with simulated UPS (no NUT needed)"
	@echo "tunnel     ssh tunnel localhost:$(NUT_PORT) -> $(NUT_HOST) upsd (keep running)"
	@echo "run        run against NUT via the tunnel (settings: ~/.config/nups/config.toml)"
	@echo "token      print the access token ($(CONF_DIR)/token.txt)"
	@echo "install    install binary, UI, config (if missing) and systemd user units"
	@echo "enable     enable and start nups + nups-tunnel user services"

web:
	cd ./web && (yarn install --immutable 2>/dev/null || yarn install)
	cd ./web && yarn build

backend:
	cd ./backend && cargo build --release

build: web backend

test:
	cd ./backend && cargo test
	cd ./web && yarn build

run-mock: build
	cd ./backend && $(BIN) --mock --listen $(LISTEN)

run: build
	cd ./backend && $(BIN) --nut-addr 127.0.0.1:$(NUT_PORT) --listen $(LISTEN)

tunnel:
	ssh -N -o ControlPath=none -o ControlMaster=no -o ExitOnForwardFailure=yes -o ServerAliveInterval=15 -L 127.0.0.1:$(NUT_PORT):127.0.0.1:3493 $(NUT_HOST)

token:
	@cat $(CONF_DIR)/token.txt

install: build
	install -d $(HOME)/.local/bin $(CONF_DIR) $(DATA_DIR) $(UNIT_DIR)
	install -m 755 $(BIN) $(HOME)/.local/bin/nups
	rm -rf $(DATA_DIR)/web && cp -r web/dist $(DATA_DIR)/web
	[ -e $(CONF_DIR)/config.toml ] || install -m 600 contrib/config.example.toml $(CONF_DIR)/config.toml
	chmod 600 $(CONF_DIR)/config.toml; chmod 700 $(CONF_DIR)
	install -m 644 contrib/nups.service contrib/nups-tunnel.service $(UNIT_DIR)/
	systemctl --user daemon-reload

enable:
	systemctl --user enable --now nups-tunnel.service nups.service
