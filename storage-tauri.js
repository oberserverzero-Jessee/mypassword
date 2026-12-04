const TauriVaultStorage = (() => {
    const invoke = async (name, args) => {
        try { return await window.__TAURI__.core.invoke(name, args); }
        catch (error) {
            if (error && typeof error === "object" && error.message) {
                const converted = new Error(error.message);
                converted.name = error.name || "Error";
                throw converted;
            }
            throw new Error(String(error));
        }
    };

    class TauriVault {
        constructor(session) { this.session = session; }
        call(name, args = {}) { return invoke(name, { session: this.session, ...args }); }
        scan() { return this.call("vault_scan"); }
        readLayout() { return this.call("vault_read_layout"); }
        writeLayout(expected, source) { return this.call("vault_write_layout", { expected, source }); }
        readRecord(path) { return this.call("vault_read_record", { path }); }
        writeRecord(path, expected, source) { return this.call("vault_write_record", { path, expected, source }); }
        moveRecord(fromPath, toPath, expected, source) {
            return this.call("vault_move_record", { fromPath, toPath, expected, source });
        }
        createRecord(path, source) { return this.call("vault_create_record", { path, source }); }
        backupRecord(path, expected, reason, id) {
            return this.call("vault_backup_record", { path, expected, reason, id });
        }
        deleteRecord(path, expected, id) {
            return this.call("vault_delete_record", { path, expected, id });
        }
        writeExport(name, source) { return this.call("vault_write_export", { name, source }); }
        pickCsv() { return this.call("vault_pick_csv"); }
        close() { return this.call("vault_close"); }
    }

    return {
        async open() {
            const session = await invoke("vault_choose");
            return session ? new TauriVault(session) : null;
        }
    };
})();
