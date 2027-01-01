/**
 * SECURITY AUDIT, not an implementation: demonstrate real pinned store paths
 * and the limits of a simple database-level plaintext guard. All DBs/keys
 * synthetic and isolated; the Bun test-process guard blocks the real vault.
 */
import { Database } from "bun:sqlite";
import { afterEach, beforeEach, expect, test, vi } from "bun:test";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import * as vault from "@oh-my-pi/pi-ai/auth/credential-cipher";
import { SqliteAuthCredentialStore } from "@oh-my-pi/pi-ai/auth/sqlite-credential-store";
import { importApiKeyRequireEncryption } from "@oh-my-pi/pi-ai/auth/required-encrypted-import";
import { ensureSqliteLockShim, getAgentDbPath } from "@oh-my-pi/pi-utils";
import { UserSecretStore } from "../src/secrets/store";

const cipher = new vault.CredentialCipher(Buffer.alloc(32, 79));
const fake = "synthetic-audit-api-key-no-value";
const named = "synthetic-audit-named-secret-no-value";
let root: string;
let agentDir: string;
let dbPath: string;
beforeEach(() => {
	ensureSqliteLockShim();
	root = fs.mkdtempSync(path.join(os.tmpdir(), "omp-vault-lifecycle-audit-"));
	agentDir = path.join(root, "agent");
	fs.mkdirSync(agentDir, { mode: 0o700 });
	dbPath = getAgentDbPath(agentDir);
	if (path.resolve(dbPath) !== path.resolve(agentDir, "agent.db")) throw new Error("Isolated non-redirected fixture required");
});
afterEach(() => {
	vi.restoreAllMocks();
	fs.rmSync(root, { recursive: true, force: true });
});
function raw(table: "auth_credentials" | "user_secrets") {
	using db = new Database(dbPath, { readonly: true });
	return db.query<{ data: string; salt: string | null }, []>(`SELECT data, salt FROM ${table}`).all();
}
async function prepare() {
	const auth = new SqliteAuthCredentialStore(new Database(dbPath), { cipher, encrypt: true });
	try {
		await auth.saveApiKey("fake-a", fake);
	} finally { auth.close(); }
	if (process.platform !== "win32") fs.chmodSync(dbPath, 0o600);
	const secrets = await UserSecretStore.open(agentDir, { cipher });
	try { secrets.set("fake-secret", named); } finally { secrets.close(); }
}
test("ordinary unlock without encrypt writes plaintext even when it holds the correct vault cipher", async () => {
	await prepare();
	vi.spyOn(vault, "loadCredentialCipher").mockResolvedValue(cipher);
	const auth = await SqliteAuthCredentialStore.open(dbPath);
	try { await auth.saveApiKey("fake-b", fake + "-second"); } finally { auth.close(); }
	expect(raw("auth_credentials").some(r => r.salt === null && r.data.includes(fake + "-second"))).toBe(true);
});
test("ordinary explicit encrypt:false uses correct key to unseal both credential and named-secret rows", async () => {
	await prepare();
	expect(raw("auth_credentials").every(r => !!r.salt)).toBe(true);
	expect(raw("user_secrets").every(r => !!r.salt)).toBe(true);
	vi.spyOn(vault, "loadCredentialCipher").mockResolvedValue(cipher);
	const auth = await SqliteAuthCredentialStore.open(dbPath, { encrypt: false });
	auth.close();
	expect(raw("auth_credentials").some(r => r.salt === null && r.data.includes(fake))).toBe(true);
	expect(raw("user_secrets").some(r => r.salt === null && r.data === named)).toBe(true);
});
test("named-secret store writes plaintext after existing sealed rows become unavailable", async () => {
	await prepare();
	vi.spyOn(vault, "loadCredentialCipher").mockResolvedValue(undefined);
	const store = await UserSecretStore.open(agentDir);
	try {
		expect(store.encrypted).toBe(false);
		store.set("fake-new", named + "-second");
	} finally { store.close(); }
	expect(raw("user_secrets").some(r => r.salt === null && r.data === named + "-second")).toBe(true);
});
test("database trigger prototype blocks plaintext downgrade but is not enough for existing strict importer/schema", async () => {
	await prepare();
	using db = new Database(dbPath);
	for (const table of ["auth_credentials", "user_secrets"]) {
		for (const event of ["INSERT", "UPDATE"]) {
			db.run(`CREATE TRIGGER studio_guard_${table}_${event.toLowerCase()} BEFORE ${event} ON ${table}
				WHEN NEW.salt IS NULL OR typeof(NEW.salt) != 'text' OR NEW.salt = ''
				BEGIN SELECT RAISE(ABORT, 'sealed required'); END`);
		}
	}
	vi.spyOn(vault, "loadCredentialCipher").mockResolvedValue(cipher);
	const auth = await SqliteAuthCredentialStore.open(dbPath);
	try {
		await expect(auth.saveApiKey("fake-b", fake + "-blocked")).rejects.toThrow("sealed required");
	} finally { auth.close(); }
	await expect(SqliteAuthCredentialStore.open(dbPath, { encrypt: false })).rejects.toThrow("sealed required");
	expect(raw("auth_credentials").every(r => !!r.salt && !r.data.includes(fake))).toBe(true);
	expect(raw("user_secrets").every(r => !!r.salt && !r.data.includes(named))).toBe(true);
	vi.spyOn(vault, "loadCredentialCipher").mockResolvedValue(undefined);
	const secrets = await UserSecretStore.open(agentDir);
	try {
		expect(() => secrets.set("fake-new", named + "-blocked")).toThrow("sealed required");
	} finally { secrets.close(); }
	vi.spyOn(vault, "loadRequiredCredentialCipher").mockResolvedValue(cipher);
	// Deliberate existing strict schema gate: not compatible with added triggers.
	await expect(importApiKeyRequireEncryption(dbPath, "fake-b", fake + "-blocked")).rejects.toThrow("initialized OMP v9");
	// A salt-only trigger cannot authenticate ciphertext from another key,
	// nor prevent stock-runtime corruption recovery from making a new DB.
	expect(raw("auth_credentials").length).toBe(1);
});
