/* One storage contract for the existing Web UI and the Tauri desktop shell. */
const VaultStorage = {
    async open() {
        if (window.__TAURI__?.core?.invoke) return TauriVaultStorage.open();
        return WebVaultStorage.open();
    }
};
