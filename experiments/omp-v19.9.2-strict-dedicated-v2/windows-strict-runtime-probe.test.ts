/** Windows CI only. Unique disposable synthetic OS vault slot, never global. */
import { expect, test, vi } from "bun:test";
import { Database } from "bun:sqlite";
import * as fs from "node:fs";
import * as path from "node:path";
import * as os from "node:os";
import { randomBytes, randomUUID } from "node:crypto";
import * as vault from "@oh-my-pi/pi-ai/auth/credential-cipher";
import { bootstrapFreshEncryptedDatabase, importApiKeyRequireEncryption } from "@oh-my-pi/pi-ai/auth/required-encrypted-import";
import { SqliteAuthCredentialStore } from "@oh-my-pi/pi-ai/auth/sqlite-credential-store";
import { activateStrictProfile, STRICT_ID_ENV, resetStrictProfileForTests } from "@oh-my-pi/pi-ai/auth/studio-strict-profile";
import { UserSecretStore } from "../src/secrets/store";

test("native Windows unique slot: strict profile bootstrap, ordinary encrypted writes, missing and malformed refusal",async()=>{
	if(process.platform!=="win32")throw new Error("Windows runner required");
	const id=randomBytes(32).toString("hex"),entry=vault.dedicatedVaultEntry(id);
	const root=fs.mkdtempSync(path.join(os.tmpdir(),"omp-strict-native-windows-"));
	const agent=path.join(root,id,"agent"),file=path.join(agent,"agent.db");fs.mkdirSync(path.dirname(agent));
	const fake="synthetic-strict-runtime-api-"+randomUUID(),secret="synthetic-strict-runtime-secret-"+randomUUID();
	const raw=()=>{
		using db=new Database(file,{readonly:true});
		return ["auth_credentials","user_secrets"].map(t=>db.query<{data:string,salt:string},[]>(`SELECT data,salt FROM ${t}`).all());
	};
	let owned=false, key:string|null=null;const malformed="malformed-synthetic-master-"+randomUUID();
	try{
		if(await Bun.secrets.get(entry)!==null)throw new Error("Unexpected existing disposable slot");
		owned=true;
		const read=()=>vault.requiredCipherFromVaultRead(()=>Bun.secrets.get(entry));
		vi.spyOn(vault,"loadRequiredCredentialCipher").mockImplementation(read);
		vi.spyOn(vault,"createDedicatedCredentialCipher").mockImplementation(async()=>vault.dedicatedCipherFromFreshVault({get:()=>Bun.secrets.get(entry),set:async value=>{await Bun.secrets.set({...entry,value});}}));
		await bootstrapFreshEncryptedDatabase(agent,file,id,true);
		key=await Bun.secrets.get(entry);expect(typeof key==="string"&&Buffer.from(key,"base64").length===32).toBe(true);
		process.env[STRICT_ID_ENV]=id;
		await activateStrictProfile(agent,file,id);
		await importApiKeyRequireEncryption(file,"fake-a",fake);
		const auth=await SqliteAuthCredentialStore.open(file);
		try{
			expect(auth.getApiKey("fake-a")).toBe(fake);
			await auth.unlock();
			await auth.saveApiKey("fake-b",fake+"-updated");
			await expect(auth.unlock({encrypt:false})).rejects.toThrow("refused");
			await expect(auth.rekey(Buffer.alloc(32,3))).rejects.toThrow("refused");
		}finally{auth.close();}
		const named=await UserSecretStore.open(agent);
		try{named.set("fake-named",secret);expect(named.get("fake-named")).toBe(secret);}finally{named.close();}
		const rows=raw();
		expect(rows.flat().every(r=>!!r.salt&&!r.data.includes(fake)&&!r.data.includes(secret))).toBe(true);
		delete process.env[STRICT_ID_ENV];resetStrictProfileForTests();
		const before=fs.readFileSync(file);
		await Bun.secrets.delete(entry);
		expect(await Bun.secrets.get(entry)).toBe(null);
		process.env[STRICT_ID_ENV]=id;
		await expect(activateStrictProfile(agent,file,id)).rejects.toThrow("refused");
		await expect(SqliteAuthCredentialStore.open(file)).rejects.toThrow("refused");
		await expect(UserSecretStore.open(agent)).rejects.toThrow("refused");
		expect(fs.readFileSync(file).equals(before)).toBe(true);
		await Bun.secrets.set({...entry,value:malformed});
		await expect(activateStrictProfile(agent,file,id)).rejects.toThrow("refused");
		expect(raw()).toEqual(rows);
		expect(fs.readFileSync(file).equals(before)).toBe(true);
	}finally{
		delete process.env[STRICT_ID_ENV];resetStrictProfileForTests();vi.restoreAllMocks();
		try{if(owned){const current=await Bun.secrets.get(entry);if(current!==null){expect(current===key||current===malformed).toBe(true);await Bun.secrets.delete(entry);}expect(await Bun.secrets.get(entry)).toBe(null);}}
		finally{fs.rmSync(root,{recursive:true,force:true});}
	}
},30000);
