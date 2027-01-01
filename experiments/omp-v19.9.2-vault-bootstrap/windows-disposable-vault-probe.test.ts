/**
 * Windows-hosted CI only: a cryptographically unique disposable credential
 * name, never sh.omp.agent / credential-key. Every credential and DB is fake.
 * Actual OS-vault success/missing/malformed reads are fed to the strict
 * production write core via a test spy; the production TEST_PROCESS guard
 * remains unchanged and no existing account or vault item is accessed.
 */
import { afterEach, expect, it, vi } from "bun:test";
import { Database } from "bun:sqlite";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { randomBytes, randomUUID } from "node:crypto";
import * as vault from "@oh-my-pi/pi-ai/auth/credential-cipher";
import { bootstrapFreshEncryptedDatabase, importApiKeyRequireEncryption } from "@oh-my-pi/pi-ai/auth/required-encrypted-import";
import { SqliteAuthCredentialStore } from "@oh-my-pi/pi-ai/auth/sqlite-credential-store";

afterEach(() => vi.restoreAllMocks());

it("Windows Credential Manager disposable slot proves fresh bootstrap, strict insert and missing/malformed refusal", async () => {
	if (process.platform !== "win32") throw new Error("Windows hosted runner required");
	const entry = { service: `sh.omp.studio.experimental.${randomUUID()}`, name: "synthetic-master-probe" };
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "omp-windows-vault-probe-"));
	const profile = path.join(dir, "fresh-profile");
	const dbPath = path.join(profile, "agent.db");
	const key = `fake-disposable-api-${randomUUID()}`;
	const rejected = `fake-rejected-api-${randomUUID()}`;
	const raw = () => {
		using db = new Database(dbPath, { readonly: true });
		return db.query("SELECT id, provider, data, salt FROM auth_credentials ORDER BY id").all();
	};
	let owned = false;
	try {
		// Assert a previously unoccupied random name, never inspect or
		// overwrite the product's real master-key entry.
		if ((await Bun.secrets.get(entry)) !== null) throw new Error("Disposable vault slot not empty");
		owned = true;
		const synthetic = randomBytes(32).toString("base64");
		await Bun.secrets.set({ ...entry, value: synthetic });
		expect((await Bun.secrets.get(entry)) === synthetic).toBe(true);
		const read = () => vault.requiredCipherFromVaultRead(() => Bun.secrets.get(entry));
		const first = await read();
		vi.spyOn(vault, "loadRequiredCredentialCipher").mockImplementation(read);
		await bootstrapFreshEncryptedDatabase(profile, dbPath);
		expect(raw()).toEqual([]);
		const store = new SqliteAuthCredentialStore(new Database(dbPath), { cipher: first, encrypt: true });
		await store.saveApiKey("unrelated-fake", "synthetic-existing-key");
		store.close();
		const before = raw();
		await importApiKeyRequireEncryption(dbPath, "fake-provider", key);
		const after = raw();
		const row = after.find((r: any) => r.provider === "fake-provider") as { data: string; salt: string } | undefined;
		if (!row) throw new Error("Missing sealed row");
		expect(!!row.salt && JSON.parse((await read()).open(row)).key === key).toBe(true);
		expect(after.filter((r: any) => r.provider !== "fake-provider")).toEqual(before);
		// Actual OS entry removal -> actual null read -> strict refusal.
		await Bun.secrets.delete(entry);
		expect(await Bun.secrets.get(entry)).toBe(null);
		await expect(importApiKeyRequireEncryption(dbPath, "fake-provider", rejected)).rejects.toThrow("unavailable or changed");
		expect(raw()).toEqual(after);
		const absentProfile=path.join(dir,"no-vault-profile");
		await expect(bootstrapFreshEncryptedDatabase(absentProfile,path.join(absentProfile,"agent.db"))).rejects.toThrow("unavailable or changed");
		expect(fs.existsSync(absentProfile)).toBe(false);
		// Actual OS entry containing malformed synthetic master -> refusal.
		await Bun.secrets.set({ ...entry, value: "malformed-synthetic-master" });
		await expect(importApiKeyRequireEncryption(dbPath, "fake-provider", rejected)).rejects.toThrow("unavailable or changed");
		expect(raw()).toEqual(after);
		for (const file of fs.readdirSync(profile)) {
			const value = fs.readFileSync(path.join(profile, file));
			expect(value.includes(Buffer.from(key)) || value.includes(Buffer.from(rejected))).toBe(false);
		}
	} finally {
		try {
			if (owned) {
				await Bun.secrets.delete(entry);
				if ((await Bun.secrets.get(entry)) !== null) throw new Error("Disposable vault cleanup failed");
			}
		} finally {
			fs.rmSync(dir, { recursive: true, force: true });
		}
	}
}, 30_000);
