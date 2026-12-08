# Security policy

Peerku is end-to-end encrypted chat software. Please report vulnerabilities privately.

- Use GitHub's **Report a vulnerability** (private security advisory) on this repository.
- Do not open a public issue for anything that could affect confidentiality, authentication or message delivery.
- Include affected component, version or commit, reproduction steps and impact.

We aim to acknowledge reports within 3 working days.

In scope: the gateway, edge-agent and Rust services, their protocols, schemas and deployment configs in this repository. Out of scope: the client application, Direct P2P mode, and findings that need a compromised client device.

What the server is designed to protect, and what it is not, is written down in [docs/security/threat-model.md](docs/security/threat-model.md).

The development certificates and passwords in `infra/` are throwaway values for local use. Reports about them being "hard-coded" are expected and will be closed.
