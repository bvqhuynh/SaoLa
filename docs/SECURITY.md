# Security baseline

Treat all web content, URLs, scripts, downloaded files and engine callbacks as untrusted. Separate privileged chrome from page content. Never expose arbitrary native IPC or filesystem access to webpages. Validate navigation schemes with a proper URL parser when implemented; define external-protocol handling explicitly. Preserve Servo TLS, origin and permission behavior; do not bypass errors. Store no secrets in logs or repository. No telemetry by default.

Threats: hostile sites, malicious downloads, origin confusion, native bridge abuse, dependency compromise, profile leakage, and (if AI is later added) indirect prompt injection. A Rust implementation alone does not establish sandboxing. Audit actual process isolation and upstream limitations before recommending everyday browsing. Use test accounts and local fixtures; no production/customer data.

Future AI is untrusted, opt-in, scoped and local by default; user approval for side effects. Proxy inspection requires explicit consent and authorized scope. No automatic trust-store modifications.

Release gate: documented security limitations, upstream license notices, pinned dependencies, dependency audit, and verified security-critical behavior. Security contact and project license remain owner decisions.
