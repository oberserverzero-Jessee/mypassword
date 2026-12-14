const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const vm = require("node:vm");
const { spawnSync } = require("node:child_process");
const { webcrypto } = require("node:crypto");
const VaultData = require("../web/data.js");

globalThis.crypto = webcrypto;
const base = fs.mkdtempSync(path.join(os.tmpdir(), "mypassword-phase2-web-"));
const external = fs.mkdtempSync(path.join(os.tmpdir(), "mypassword-phase2-csv-"));

function missing() { return new DOMException("Not found", "NotFoundError"); }
class FakeFile {
    constructor(filename) { this.filename = filename; this.kind = "file"; }
    async getFile() {
        if (!fs.existsSync(this.filename)) throw missing();
        return { size: fs.statSync(this.filename).size, text: async () => fs.readFileSync(this.filename, "utf8") };
    }
    async createWritable() {
        let buffered = "";
        return {
            write: async text => { buffered = text; },
            close: async () => { fs.writeFileSync(this.filename, buffered, "utf8"); },
            abort: async () => {}
        };
    }
}
class FakeDirectory {
    constructor(filename) { this.filename = filename; this.kind = "directory"; }
    async getDirectoryHandle(name, options = {}) {
        const target = path.join(this.filename, name);
        if (!fs.existsSync(target)) {
            if (!options.create) throw missing();
            fs.mkdirSync(target);
        }
        return new FakeDirectory(target);
    }
    async getFileHandle(name, options = {}) {
        const target = path.join(this.filename, name);
        if (!fs.existsSync(target)) {
            if (!options.create) throw missing();
            fs.writeFileSync(target, "");
        }
        return new FakeFile(target);
    }
    async removeEntry(name) { fs.unlinkSync(path.join(this.filename, name)); }
    async *entries() {
        for (const entry of fs.readdirSync(this.filename, { withFileTypes: true })) {
            const full = path.join(this.filename, entry.name);
            yield [entry.name, entry.isDirectory() ? new FakeDirectory(full) : new FakeFile(full)];
        }
    }
}

globalThis.window = {
    showDirectoryPicker: async () => new FakeDirectory(base),
    showOpenFilePicker: async () => [new FakeFile(path.join(external, "google.csv"))]
};
vm.runInThisContext(fs.readFileSync(path.join(__dirname, "..", "web", "storage-web.js"), "utf8") + "\nglobalThis.WebAdapterUnderTest = WebVaultStorage;");

async function run() {
    const fields = [
        { id: "f_url", key: "url", label: "网址", value: "https://example.invalid", secret: false,
            extraLines: ['    extra_flag: "preserved"'] },
        { id: "f_user", key: "username", label: "用户名", value: "fictional_user", secret: false },
        { id: "f_pass", key: "password", label: "密码", value: "fictional_password", secret: true }
    ];
    let source = VaultData.create({ id: "fictional", title: "Fictional", category: "digital-assets", fields,
        body: "\n## 备注\n\nOnly synthetic data.\n\n## 附件\n\n- ../Attachments/Fictional/example.txt\n" });
    source = source.replace("\nfields:", '\nunknown_meta: "preserved"\nfields:');
    const vault = await WebAdapterUnderTest.open();
    const originalPath = ["digital-assets", "fictional.md"];
    await vault.createRecord(originalPath, source);
    let scanned = await vault.scan();
    assert.equal(scanned.entries.length, 1);
    assert.equal(scanned.entries[0].source, source);
    assert.deepEqual(scanned.categories, ["digital-assets"]);

    const parsed = VaultData.parse(source, originalPath);
    const changedFields = [...parsed.fields, { id: "f_duplicate", key: "username", label: "第二用户名", value: "other_user", secret: false },
        { id: "f_recovery", key: "recovery_code", label: "恢复码", value: "fictional_code", secret: true }];
    const changed = VaultData.updateFields(parsed, changedFields, { title: "Fictional Updated",
        body: parsed.body.replace("Only synthetic data.", "Edited synthetic note.") });
    await vault.writeRecord(originalPath, source, changed);
    assert.rejects(vault.writeRecord(originalPath, source, "stale"), /modified|修改/);
    const after = VaultData.parse(await vault.readRecord(originalPath), originalPath);
    assert.equal(after.fields.length, 5);
    assert.equal(after.fields.filter(field => field.key === "username").length, 2);
    assert.equal(after.fields.at(-1).secret, true);
    assert.equal(after.meta.unknown_meta, "preserved");
    assert.equal(after.fields[0].extraLines[0], '    extra_flag: "preserved"');
    assert.match(after.body, /Edited synthetic note/);
    assert.match(after.body, /Attachments\/Fictional/);

    const movedPath = ["moved", "fictional.md"];
    const moved = VaultData.updateFields(after, after.fields, { category: "moved" });
    await vault.moveRecord(originalPath, movedPath, changed, moved);
    assert.equal(fs.existsSync(path.join(base, ...originalPath)), false);
    assert.equal(await vault.readRecord(movedPath), moved);
    const backup = await vault.deleteRecord(movedPath, moved, "fictional");
    assert.equal(fs.existsSync(path.join(base, ".Trash", backup)), true);
    assert.equal(fs.existsSync(path.join(base, ...movedPath)), false);
    await vault.createRecord(movedPath, fs.readFileSync(path.join(base, ".Trash", backup), "utf8"));

    const layout = JSON.stringify({ schema_version: 1, order: ["fictional"] }) + "\n";
    assert.equal(await vault.readLayout(), null);
    await vault.writeLayout(null, layout);
    assert.equal(await vault.readLayout(), layout);
    assert.rejects(vault.writeLayout(null, layout), /修改/);
    const csv = VaultData.exportCSV([{ ...VaultData.parse(moved, movedPath), path: movedPath }]);
    await vault.writeExport("records-fictional.csv", csv);
    assert.equal(VaultData.csvFormat(fs.readFileSync(path.join(base, "Exports", "records-fictional.csv"), "utf8")), "vault");
    assert.equal(VaultData.parseCSV(csv).length, 5);

    const google = "name,url,username,password,note\r\nExample,https://example.invalid,fictional,fictional_pw,note\r\n";
    fs.writeFileSync(path.join(external, "google.csv"), google);
    assert.equal(await vault.pickCsv(), google);
    assert.equal(VaultData.csvFormat(await vault.pickCsv()), "google");
    const importedRow = VaultData.parseGoogleCSV(google)[0];
    assert.equal(importedRow.password, "fictional_pw");
    const importedFields = [
        { key: "url", label: "网址", value: importedRow.url, secret: false },
        { key: "username", label: "用户名", value: importedRow.username, secret: false },
        { key: "password", label: "密码", value: importedRow.password, secret: true }
    ];
    const importedMarkdown = VaultData.create({ id: "google-fictional", title: importedRow.name,
        category: "imported-google", fields: importedFields, body: `\n## 备注\n\n${importedRow.note}\n` });
    await vault.createRecord(["imported-google", "google-fictional.md"], importedMarkdown);
    assert.equal(VaultData.parse(importedMarkdown, ["imported-google", "google-fictional.md"]).fields[2].secret, true);

    await vault.close();
    const reopened = await WebAdapterUnderTest.open();
    scanned = await reopened.scan();
    assert.equal(scanned.entries.length, 2);
    assert.equal(scanned.entries.find(entry => entry.path.at(-1) === "fictional.md").source, moved);
    assert.equal(scanned.entries.find(entry => entry.path.at(-1) === "google-fictional.md").source, importedMarkdown);
    assert.equal(await reopened.readLayout(), layout);
    const separateProcess = spawnSync(process.execPath, ["-e", `
        const assert = require('node:assert/strict');
        const fs = require('node:fs');
        const path = require('node:path');
        const [root, modelPath] = process.argv.slice(1);
        const model = require(modelPath);
        const md = fs.readFileSync(path.join(root, 'moved', 'fictional.md'), 'utf8');
        const parsed = model.parse(md, ['moved', 'fictional.md']);
        assert.equal(parsed.fields.length, 5);
        assert.equal(parsed.meta.unknown_meta, 'preserved');
        assert.deepEqual(JSON.parse(fs.readFileSync(path.join(root, 'layout.json'), 'utf8')).order, ['fictional']);
    `, base, path.join(__dirname, "..", "web", "data.js")], { encoding: "utf8" });
    assert.equal(separateProcess.status, 0, separateProcess.stderr);
    console.log("Web adapter and data model: synthetic lifecycle passed");
}

run().catch(error => { console.error(error); process.exitCode = 1; }).finally(() => {
    fs.rmSync(base, { recursive: true, force: true });
    fs.rmSync(external, { recursive: true, force: true });
});
