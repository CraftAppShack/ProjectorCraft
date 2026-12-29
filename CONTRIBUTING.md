# Contributing to this Project

Thank you for your interest in contributing! Whether it's a bug fix, a new feature, or a documentation improvement, your help is always appreciated.

## How to Contribute

1. **Open an Issue:** For larger changes or new features, please open an issue first so we can discuss the idea beforehand.
2. **Fork & Branch:** Fork the repository and create a new branch for your changes (e.g., `fix/login-bug` or `feature/dark-mode`).
3. **Pull Request:** Submit your changes as a Pull Request and briefly describe what you changed and why.

## License and Copyright

This project is licensed under the **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)**.

By submitting a Pull Request, you agree that your contributions will be licensed under the same terms.

* **Existing files:** Please leave any existing SPDX license headers untouched.
* **New files:** You are welcome to include an SPDX header at the top of newly created source files:
  ```text
  // SPDX-FileCopyrightText: 2026 Your Name
  // SPDX-License-Identifier: GPL-3.0-or-later
  ```
* **Dependencies & SBOM:** If you add a new external crate or third-party asset, please document its license and source in [`docs/SBOM.md`](docs/SBOM.md) (verified automatically by `cargo test --workspace`).
