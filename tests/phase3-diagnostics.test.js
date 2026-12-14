const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const project = path.resolve(__dirname, "..");
const config = JSON.parse(fs.readFileSync(path.join(project, "src-tauri/tauri.conf.json"), "utf8"));
const capability = JSON.parse(fs.readFileSync(path.join(project, "src-tauri/capabilities/default.json"), "utf8"));
const html = fs.readFileSync(path.join(project, "web/index.html"), "utf8");
assert.equal(config.app.windows[0].visible, false);
assert(capability.permissions.includes("core:window:allow-close"));
assert(capability.permissions.includes("core:window:allow-show"));
assert.match(html, /id="home-view"[^>]*class="home-view"(?![^>]*hidden)/);
assert.match(html, /id="vault-view"[^>]*class="shell"[^>]*hidden/);
assert.match(html, /<body data-view="home">/);
assert.match(html, /id="open-error-dialog"/);

const ipcError = { name: "StorageError", message: "无法查询挂载状态。", code: "MOUNT_QUERY_FAILED",
    stage: "VC_MOUNT_QUERY", native_code: 5, process_exit_code: 7, retryable: true, cleanup_code: null };
const source = fs.readFileSync(path.join(project, "web/storage-tauri.js"), "utf8");
const context = { window: { __TAURI__: { core: { invoke: async () => { throw ipcError; } } } } };
vm.runInNewContext(`${source}\nglobalThis.adapter = TauriVaultStorage;`, context);
const adapter = context.adapter;

(async () => {
    let converted;
    try { await adapter.open(); } catch (error) { converted = error; }
    assert(converted);
    assert.equal(converted.code, "MOUNT_QUERY_FAILED");
    assert.equal(converted.stage, "VC_MOUNT_QUERY");
    assert.equal(converted.native_code, 5);
    assert.equal(converted.process_exit_code, 7);
    assert.equal(converted.retryable, true);
    assert.match(adapter.describeError(converted), /无法查询 VeraCrypt 挂载状态/);
    assert.match(adapter.describeError(converted), /VC_MOUNT_QUERY \/ MOUNT_QUERY_FAILED \/ Windows 5 \/ VeraCrypt exit 7/);

    const scan = adapter.stageError(new Error("虚构扫描错误"), "VAULT_SCAN", "SCAN_FAILED");
    const original = adapter.attachCleanupError(scan, { code: "UNMOUNT_FAILED" });
    assert.equal(original, scan);
    assert.equal(original.message, "虚构扫描错误");
    assert.equal(original.stage, "VAULT_SCAN");
    assert.equal(original.cleanup_code, "UNMOUNT_FAILED");
    assert.match(adapter.describeError(original), /后续清理也未完成/);
    for (const [stage, code, expected] of [
        ["VC_LAUNCH", "VERACRYPT_NOT_FOUND", "找不到 VeraCrypt 程序"],
        ["VC_LAUNCH", "CONTAINER_NOT_FOUND", "找不到加密容器"],
        ["VC_LAUNCH", "USER_CANCELLED", "操作已取消"],
        ["VC_LAUNCH", "DRIVE_OCCUPIED", "盘符已被占用，请更改挂载盘符后重试"],
        ["SETTINGS", "CONTAINER_ALREADY_MOUNTED", "该卷已挂载"],
        ["VC_MOUNT_RESULT", "MOUNT_FAILED_OR_CANCELLED", "未能解锁容器"],
        ["VC_MOUNT_QUERY", "MOUNT_QUERY_FAILED", "无法查询 VeraCrypt"],
        ["VC_IDENTITY_VERIFY", "MOUNT_IDENTITY_UNKNOWN", "无法确认卷身份"],
        ["VC_IDENTITY_VERIFY", "MOUNT_IDENTITY_MISMATCH", "不是已配置容器"],
        ["VAULT_DIRECTORY_CHECK", "VAULT_DIRECTORY_NOT_FOUND", "找不到指定密码库目录"],
        ["VAULT_ROOT_AUTH", "ACCESS_DENIED", "无权访问"],
        ["VAULT_SCAN", "FILE_NOT_FOUND", "找不到指定文件"],
        ["VAULT_SCAN", "SCAN_FAILED", "扫描失败"],
        ["FILE_WRITE", "WRITE_FAILED", "保存失败"],
        ["FILE_WRITE", "EXTERNAL_CHANGE", "其他程序修改"],
        ["VC_UNMOUNT", "UNMOUNT_FAILED", "仍处于挂载状态"]
    ]) {
        const failure = adapter.stageError(new Error("虚构错误"), stage, code);
        assert.match(adapter.describeError(failure), new RegExp(expected));
        assert.match(adapter.describeError(failure), new RegExp(stage));
    }
    assert(!source.includes("Uncategorized"));
    console.log("Phase 3.1 diagnostics: permission, initial view and error mapping passed");
})().catch(error => { console.error(error); process.exitCode = 1; });
