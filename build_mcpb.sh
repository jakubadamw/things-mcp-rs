#!/bin/bash

set -e

echo "Building Things MCP bundle (.mcpb)..."

# Build the server. The bundle carries the binary itself, so it runs on
# machines without a Rust toolchain, but only on the architecture it was
# built for (Apple silicon or Intel).
echo "Compiling things-mcp..."
cargo build --release --locked

# Clean previous build
echo "Cleaning previous builds..."
rm -rf dist/
mkdir -p dist/

# Create temporary directory for bundle contents
TEMP_DIR=$(mktemp -d)
echo "Using temporary directory: $TEMP_DIR"

# Copy the manifest, the licences the binary is distributed under, and the
# binary the manifest points at
cp manifest.json LICENSE LICENSE-APACHE "$TEMP_DIR/"
mkdir -p "$TEMP_DIR/server"
cp target/release/things-mcp "$TEMP_DIR/server/things-mcp"

# Extract version from manifest.json
VERSION=$(grep '"version"' manifest.json | head -1 | sed 's/.*"version": *"\([^"]*\)".*/\1/')

# Use mcpb pack to create the package
# Install with "npm install -g @anthropic-ai/mcpb"
echo "Packaging with mcpb pack..."
mcpb pack "$TEMP_DIR" "dist/things-mcp-${VERSION}.mcpb"

# Clean up temp directory
rm -rf "$TEMP_DIR"

echo "MCPB package created successfully: dist/things-mcp-${VERSION}.mcpb"
ls -la dist/

echo "Build completed successfully!"
