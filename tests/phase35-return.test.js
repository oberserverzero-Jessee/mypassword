const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const path = require("node:path");

const source = fs.readFileSync(path.join(__dirname, "../web/app.js"), "utf8");
const cut = (start, end) => source.slice(source.indexOf(start), source.indexOf(end));

function scenario(retryFails = false) {
    const elements = new Map();
    const element = id => {
        if (!elements.has(id)) elements.set(id, {
            hidden: false, disabled: false, open: false, textContent: "", listeners: {},
            addEventListener(name, callback) { this.listeners[name] = callback; },
            showModal() { this.open = true; }, close() { this.open = false; }
        });
        return elements.get(id);
    };
    let retryCalls = 0;
    let closeCalls = 0;
    const context = vm.createContext({
        $: element, desktop: true, root: null, vaultLoaded: false,
        lifecycleState: "Locked", busy: false, editing: false,
        document: { body: { dataset: {} } },
        TauriVaultStorage: {
            describeError: error => error.message,
            async retryUnmount() {
                retryCalls++;
                if (retryFails) throw new Error("状态仍无法核实");
            }
        },
        window: { __TAURI__: { window: { getCurrentWindow: () => ({
            async close() { closeCalls++; }
        }) } }, alert() {} }
    });
    vm.runInContext(cut("const showHome =", "function updateSettingsForm()"), context);
    vm.runInContext(cut("async function retryUnmount()", '$("lock-close-anyway").addEventListener'), context);
    vm.runInContext(cut("function openSettings()", '$("settings-open").addEventListener'), context);
    vm.runInContext(cut("async function openVault()", '$("open").addEventListener'), context);
    return { context, element, retryCalls: () => retryCalls, closeCalls: () => closeCalls };
}

async function main() {
    const one = scenario();
    vm.runInContext('showUnmountFailure(new Error("卸载失败"))', one.context);
    assert.equal(one.element("home-view").hidden, true);
    assert.equal(one.element("vault-view").hidden, true);
    assert.equal(one.element("lock-error-dialog").open, true);
    one.element("lock-return").listeners.click();
    assert.equal(one.element("home-view").hidden, false);
    assert.equal(one.element("vault-view").hidden, true);
    assert.equal(one.element("pending-unmount").hidden, false);
    assert.match(one.element("pending-unmount-message").textContent, /卸载失败/);
    assert.equal(one.element("home-open").disabled, true);
    assert.equal(one.element("settings-open").disabled, true);
    assert.equal(vm.runInContext("lifecycleState", one.context), "UnmountFailed");
    vm.runInContext("openSettings()", one.context);
    assert.equal(one.element("settings-dialog").open, false);
    await vm.runInContext("openVault()", one.context);
    assert.equal(one.element("lock-error-dialog").open, false);
    one.element("pending-options").listeners.click();
    assert.equal(one.element("lock-error-dialog").open, true);
    await vm.runInContext("retryUnmount()", one.context);
    assert.equal(one.retryCalls(), 1);
    assert.equal(one.closeCalls(), 1);
    assert.equal(one.element("pending-unmount").hidden, true);
    assert.equal(vm.runInContext("lifecycleState", one.context), "Locked");

    const two = scenario(true);
    vm.runInContext('showUnmountFailure(new Error("卸载失败"))', two.context);
    two.element("lock-return").listeners.click();
    await vm.runInContext("retryUnmount()", two.context);
    assert.equal(two.closeCalls(), 0);
    assert.equal(vm.runInContext("lifecycleState", two.context), "UnmountFailed");
    assert.equal(two.element("lock-error-dialog").open, true);
    assert.equal(two.element("vault-view").hidden, true);
    console.log("Phase 3.5 Return and Retry UI states passed");
}

main().catch(error => { console.error(error); process.exitCode = 1; });
