# Dedicated vault lifecycle audit: hosted Windows evidence

This is negative evidence, not a finished dedicated credential storage implementation. See the [audit, verified fixtures, and proposed strict-profile protocol](../experiments/studio-managed-vault-audit/README.md).

- Verified branch `phase5-managed-vault-audit`, commit `e9a735e46ede64397ecfc7b95ef694832a15ab56`.
- Hosted [Windows run 53217118817](https://github.com/linzhelan/omp-studio-rust/actions/runs/53217118817), [job 164798992351](https://github.com/linzhelan/omp-studio-rust/actions/runs/53217118817/job/164798992351), completed 2027-01-01 23:36 UTC, **success**. Pinned upstream OMP v19.9.2, combined patch, Bun 1.5.0; only synthetic isolated DB and mocked cipher, no real OS vault reads/writes. Linux and Windows each **4 pass, 0 fail, 14 assertions**.

The following downgrade risks were reproduced through actual SQLite store entry points on both operating systems:

1. Ordinary unlock without specifying encryption writes plaintext despite holding the correct cipher.
2. Explicit ordinary `encrypt:false` unseals both credential and named-secret data.
3. Named-secret store writes plaintext when a previously available sealing key becomes unavailable.
4. A salt-only prototype DB trigger stops these writes but is deliberately disallowed by the existing strict importer schema check; this is not a complete key routing or lifecycle solution.

These tests confirm that changing the vault service name, wrapping a one-time encrypted write, or adding database triggers cannot by themselves justify claiming durable strict GUI credential storage. The existing [strict import/fresh-bootstrap Windows result](EXPERIMENTAL-VAULT-BOOTSTRAP-WINDOWS-EVIDENCE.md) is the only verified positive experiment and still requires an existing verified global master key. No official runtime, release, main branch, real key or user profile was touched.
