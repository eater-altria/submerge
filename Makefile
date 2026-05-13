IMAGE     ?= submerge
TAG       ?= latest
PLATFORMS  = linux/amd64,linux/arm64

.PHONY: build push up down logs

# Build for both platforms and push to registry
# Usage: make push IMAGE=yourname/submerge
push:
	docker buildx build \
		--platform $(PLATFORMS) \
		--tag $(IMAGE):$(TAG) \
		--push \
		.

# Build for local architecture only (for testing, no push)
build:
	docker build --tag $(IMAGE):$(TAG) .

# Start with docker compose
up:
	docker compose up -d

down:
	docker compose down

logs:
	docker compose logs -f
