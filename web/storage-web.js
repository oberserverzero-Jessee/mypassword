const WebVaultStorage = (() => {
    async function directoryAt(root, parts, create = false) {
        let directory = root;
        for (const part of parts) directory = await directory.getDirectoryHandle(part, { create });
        return directory;
    }

    async function fileAt(root, path, create = false) {
        const parent = await directoryAt(root, path.slice(0, -1), create);
        return { parent, file: await parent.getFileHandle(path.at(-1), { create }) };
    }

    async function writeAndVerify(file, source) {
        const writable = await file.createWritable();
        try { await writable.write(source); await writable.close(); }
        catch (error) { await writable.abort().catch(() => {}); throw error; }
        const verified = await (await file.getFile()).text();
        if (verified !== source) throw new Error("写入后校验失败；编辑内容仍保留在窗口中。");
        return verified;
    }

    class WebVault {
        constructor(handle) { this.handle = handle; }
        async scan() {
            const entries = [], categories = [], warnings = [];
            async function visit(directory, path) {
                for await (const [name, handle] of directory.entries()) {
                    if (handle.kind === "directory") {
                        if (["Attachments", "Exports"].includes(name) || name.startsWith(".")) continue;
                        categories.push([...path, name].join("/"));
                        await visit(handle, [...path, name]);
                    } else if (/\.md$/i.test(name)) {
                        const filePath = [...path, name];
                        try {
                            const file = await handle.getFile();
                            if (file.size > 2_000_000) throw new Error("文件超过 2 MB");
                            entries.push({ path: filePath, source: await file.text() });
                        } catch (error) { warnings.push(`${filePath.join("/")}: ${error.message}`); }
                    }
                }
            }
            await visit(this.handle, []);
            return { entries, categories, warnings };
        }
        async readLayout() {
            try { return await (await (await this.handle.getFileHandle("layout.json")).getFile()).text(); }
            catch (error) { if (error.name === "NotFoundError") return null; throw error; }
        }
        async writeLayout(expected, source) {
            if (await this.readLayout() !== expected) throw new Error("layout.json 已在其他程序中修改，请重新打开密码库");
            const file = await this.handle.getFileHandle("layout.json", { create: true });
            return writeAndVerify(file, source);
        }
        async readRecord(path) {
            const { file } = await fileAt(this.handle, path);
            return (await file.getFile()).text();
        }
        async writeRecord(path, expected, source) {
            const { file } = await fileAt(this.handle, path);
            if (await (await file.getFile()).text() !== expected) throw new Error("文件已被其他程序修改。请重新打开密码库后再编辑。");
            return writeAndVerify(file, source);
        }
        async moveRecord(fromPath, toPath, expected, source) {
            if (await this.readRecord(fromPath) !== expected) throw new Error("文件已被其他程序修改。请重新打开密码库后再编辑。");
            let destination;
            try { await fileAt(this.handle, toPath); throw new Error("目标分类中已有同名 Markdown 文件。"); }
            catch (error) { if (error.name !== "NotFoundError") throw error; }
            const { parent, file } = await fileAt(this.handle, toPath, true);
            destination = parent;
            try {
                const verified = await writeAndVerify(file, source);
                if (await this.readRecord(fromPath) !== expected) throw new Error("移动分类时原文件被外部修改，操作已停止。");
                const oldParent = await directoryAt(this.handle, fromPath.slice(0, -1));
                await oldParent.removeEntry(fromPath.at(-1));
                return verified;
            } catch (error) {
                try {
                    const text = await (await file.getFile()).text();
                    if (text === source || text === "") await destination.removeEntry(toPath.at(-1));
                } catch { /* Keep unexpected destination content for manual review. */ }
                throw error;
            }
        }
        async createRecord(path, source) {
            try {
                await fileAt(this.handle, path);
                const error = new Error("目标目录中已有同名 Markdown 文件。");
                error.name = "AlreadyExistsError";
                throw error;
            }
            catch (error) { if (error.name !== "NotFoundError") throw error; }
            const { file } = await fileAt(this.handle, path, true);
            return writeAndVerify(file, source);
        }
        async backupRecord(path, expected, reason, id) {
            if (await this.readRecord(path) !== expected) throw new Error("文件已被其他程序修改，请重新打开密码库。");
            const trash = await this.handle.getDirectoryHandle(".Trash", { create: true });
            const name = `${reason}-${id}-${Date.now()}-${crypto.randomUUID().slice(0, 8)}.md`;
            const file = await trash.getFileHandle(name, { create: true });
            await writeAndVerify(file, expected);
            return name;
        }
        async deleteRecord(path, expected, id) {
            const backup = await this.backupRecord(path, expected, "record", id);
            if (await this.readRecord(path) !== expected) throw new Error("删除前原文件被外部修改，操作已停止。");
            const parent = await directoryAt(this.handle, path.slice(0, -1));
            await parent.removeEntry(path.at(-1));
            return backup;
        }
        async writeExport(name, source) {
            const folder = await this.handle.getDirectoryHandle("Exports", { create: true });
            const file = await folder.getFileHandle(name, { create: true });
            await writeAndVerify(file, source);
            return `Exports/${name}`;
        }
        async pickCsv() {
            if (!window.showOpenFilePicker) throw new Error("当前浏览器不支持 CSV 文件选择。");
            const [file] = await window.showOpenFilePicker({ startIn: this.handle,
                types: [{ description: "CSV", accept: { "text/csv": [".csv"] } }] });
            return (await file.getFile()).text();
        }
        async close() { /* Browser directory permission follows the page lifecycle. */ }
    }

    return {
        async open() {
            if (!window.showDirectoryPicker) throw new Error("请使用支持 File System Access API 目录选择的浏览器。");
            const handle = await window.showDirectoryPicker({ id: "mypassword-vault", mode: "readwrite" });
            return new WebVault(handle);
        }
    };
})();
