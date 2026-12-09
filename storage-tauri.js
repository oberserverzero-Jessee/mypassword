const TauriVaultStorage = (() => {
    const messages = {
        VERACRYPT_NOT_FOUND: "找不到 VeraCrypt 程序。",
        CONTAINER_NOT_FOUND: "找不到加密容器。",
        USER_CANCELLED: "操作已取消。",
        MOUNT_FAILED_OR_CANCELLED: "VeraCrypt 未能解锁容器，或操作已取消。",
        DRIVE_OCCUPIED: "目标盘符已被占用，请更改挂载盘符后重试。",
        CONTAINER_ALREADY_MOUNTED: "该卷已挂载，请卸载后重试或切换到手动模式。",
        MOUNT_NOT_FOUND: "VeraCrypt 已结束，但目标盘符未显示已挂载卷。",
        MOUNT_QUERY_FAILED: "无法查询 VeraCrypt 挂载状态。",
        MOUNT_IDENTITY_UNKNOWN: "已挂载，但无法确认卷身份。",
        MOUNT_IDENTITY_MISMATCH: "目标盘符挂载的不是已配置容器。",
        VAULT_DIRECTORY_NOT_FOUND: "已解锁加密卷，但找不到指定密码库目录。",
        ACCESS_DENIED: "无权访问指定文件或目录。",
        FILE_NOT_FOUND: "找不到指定文件或目录。",
        WRITE_FAILED: "保存失败，原文件未能完成更新。",
        EXTERNAL_CHANGE: "文件已被其他程序修改，请重新加载。",
        UNMOUNT_FAILED: "加密卷仍处于挂载状态，请检查占用程序。",
        SCAN_FAILED: "密码库扫描失败。"
    };
    const describeError = error => {
        const message = messages[error?.code] || error?.message || "操作失败。";
        const detail = [error?.stage, error?.code, Number.isInteger(error?.native_code) ? `Windows ${error.native_code}` : null,
            Number.isInteger(error?.process_exit_code) ? `VeraCrypt exit ${error.process_exit_code}` : null]
            .filter(Boolean).join(" / ");
        const cleanup = error?.cleanup_code ? "；后续清理也未完成，请检查 VeraCrypt 挂载列表" : "";
        return `${message}${detail ? `（${detail}）` : ""}${cleanup}`;
    };
    const stageError = (error, stage, code) => {
        const converted = error && typeof error === "object" && typeof error.message === "string"
            ? error : new Error(String(error));
        if (!converted.stage) converted.stage = stage;
        if (!converted.code) converted.code = code;
        converted.retryable = true;
        return converted;
    };
    const attachCleanupError = (original, cleanup) => {
        original.cleanup_code = cleanup?.code || "CLEANUP_FAILED";
        return original;
    };
    const invoke = async (name, args) => {
        try { return await window.__TAURI__.core.invoke(name, args); }
        catch (error) {
            if (error && typeof error === "object" && error.message) {
                const converted = new Error(error.message);
                converted.name = error.name || "Error";
                converted.code = error.code || "IPC_ERROR";
                converted.stage = error.stage || null;
                converted.native_code = Number.isInteger(error.native_code) ? error.native_code : null;
                converted.process_exit_code = Number.isInteger(error.process_exit_code) ? error.process_exit_code : null;
                converted.retryable = Boolean(error.retryable);
                converted.cleanup_code = error.cleanup_code || null;
                throw converted;
            }
            const converted = new Error(String(error));
            converted.code = "IPC_ERROR";
            throw converted;
        }
    };

    class TauriVault {
        constructor(session, path) { this.session = session; this.displayPath = path; }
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
        openUrl(url) { return this.call("vault_open_url", { url }); }
        close() { return this.call("vault_close"); }
    }

    return {
        describeError,
        stageError,
        attachCleanupError,
        async open() {
            const opened = await invoke("vault_open");
            return opened ? new TauriVault(opened.session, opened.path) : null;
        },
        settings() { return invoke("settings_get"); },
        bootstrapStatus() { return invoke("settings_bootstrap_status"); },
        initializeSettings(migrate) { return invoke("settings_initialize", { migrate }); },
        saveSettings(settings) { return invoke("settings_save", { settings }); },
        pickProgram() { return invoke("settings_pick_program"); },
        pickContainer() { return invoke("settings_pick_container"); },
        unmountPending() { return invoke("vault_unmount_pending"); },
        pendingStatus() { return invoke("vault_pending_status"); },
        abandonPending() { return invoke("vault_abandon_pending"); },
        retryUnmount() { return invoke("vault_retry_unmount"); }
    };
})();
