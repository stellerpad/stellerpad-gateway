# Contributing to StellerPad RPC

Thank you for your interest in contributing to **StellerPad RPC**! We welcome contributions of all kinds, including bug fixes, feature requests, documentation improvements, and architectural suggestions.

## Development Setup

To get started with local development:

1. **Install Rust**: Make sure you have Rust stable installed (1.75+ is recommended).
2. **Clone the repository**:
   ```bash
   git clone https://github.com/StellerPad/stellerpad-rpc.git
   cd stellerpad-rpc
   ```
3. **Run the gateway**:
   ```bash
   cargo run -- config.toml
   ```

## Development Guidelines

- **Code Style**: Code should be clean, modular, and well-commented.
- **Formatting**: Format your code using `cargo fmt` before submitting.
- **Clippy**: Run `cargo clippy -- -D warnings` to make sure there are no warnings or common lint errors.
- **Testing**: Ensure that all tests pass before opening a Pull Request:
   ```bash
   cargo test
   ```

## Submitting Pull Requests

1. **Fork** the repository and create your branch from `main`.
2. Write clear, semantic commit messages.
3. Make sure to update documentation (`README.md`, `ARCHITECTURE.md`, etc.) if your changes alter the user experience or architecture.
4. Push your changes and open a **Pull Request** against our `main` branch.

## Getting Help

If you have any questions or get stuck, feel free to open a GitHub Discussion or reach out to us in our community Discord.
