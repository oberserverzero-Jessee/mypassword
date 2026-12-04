/* Local-only parser for the vault's schema_version 1 Markdown format. */
const VaultData = (() => {
    const ID = /^[A-Za-z0-9][A-Za-z0-9_-]*$/;
    const KEY = /^[^\r\n]*$/;
    const CSV_COLUMNS = ["id", "title", "category", "updated", "field_key", "field_label", "field_value", "field_secret", "field_order", "body", "field_id"];
    function localDate() {
        const now = new Date();
        return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
    }

    function scalar(raw) {
        const value = raw.trim();
        if (value.startsWith('"')) return JSON.parse(value);
        if (value.startsWith("'")) {
            if (!value.endsWith("'")) throw new Error("未闭合的 YAML 字符串");
            return value.slice(1, -1).replace(/''/g, "'");
        }
        if (value === "true") return true;
        if (value === "false") return false;
        if (value === "null") return null;
        if (/^[>|]/.test(value)) throw new Error("暂不支持 YAML 多行标量，请使用双引号及 \\n");
        return value;
    }

    function parse(text, path) {
        const source = text.replace(/^\uFEFF/, "");
        const match = source.match(/^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/);
        if (!match) throw new Error("缺少 YAML Frontmatter");
        const eol = source.includes("\r\n") ? "\r\n" : "\n";
        const lines = match[1].split(/\r?\n/);
        const meta = {};
        let start = -1;
        let end = lines.length;
        for (let i = 0; i < lines.length; i++) {
            const line = lines[i];
            if (!line.trim() || line.trimStart().startsWith("#")) continue;
            if (/^\S/.test(line)) {
                if (start >= 0 && end === lines.length && i > start) end = i;
                const found = line.match(/^([A-Za-z_][\w-]*):\s*(.*)$/);
                if (!found) throw new Error(`不支持的 YAML 行：${line}`);
                if (found[1] === "fields") {
                    if (start >= 0) throw new Error("重复的 fields 区块");
                    if (found[2]) throw new Error("fields 必须使用数组区块");
                    start = i;
                } else {
                    meta[found[1]] = scalar(found[2]);
                }
            }
        }
        if (start < 0) throw new Error("缺少 fields 数组");
        const fields = [];
        let current = null;
        for (const line of lines.slice(start + 1, end)) {
            if (!line.trim()) continue;
            let found = line.match(/^\s{2}-\s+(key|id):\s*(.*)$/);
            if (found) {
                current = {};
                current[found[1]] = String(scalar(found[2]));
                fields.push(current);
                continue;
            }
            found = line.match(/^\s{4}(id|key|label|value|secret):\s*(.*)$/);
            if (!current) throw new Error(`不支持的字段行：${line}`);
            if (found) {
                if (Object.hasOwn(current, found[1])) throw new Error(`重复的字段属性：${found[1]}`);
                current[found[1]] = scalar(found[2]);
            } else if (/^\s{4}[A-Za-z_][\w-]*:\s*/.test(line) || /^\s{6,}\S/.test(line) || /^\s{4}#/.test(line)) {
                (current.extraLines ||= []).push(line);
            } else throw new Error(`不支持的字段行：${line}`);
        }
        if (String(meta.schema_version) !== "1") throw new Error("只支持 schema_version: 1");
        if (!ID.test(String(meta.id || ""))) throw new Error("id 必须是稳定的英数字、下划线或连字符");
        if (!String(meta.title || "").trim()) throw new Error("缺少 title");
        const explicitIds = new Set(fields.map(field => field.id).filter(Boolean));
        const ids = new Set();
        for (const [index, field] of fields.entries()) {
            field.key = String(field.key ?? "");
            if (!field.id) {
                let candidate = `legacy_${index + 1}`;
                while (explicitIds.has(candidate)) candidate += "_";
                field.id = candidate;
                explicitIds.add(candidate);
            }
            if (!ID.test(field.id) || ids.has(field.id) || !KEY.test(field.key)) throw new Error(`字段 ID 或 key 无效：${field.id}`);
            if (typeof field.label !== "string" || typeof field.value !== "string" || typeof field.secret !== "boolean") {
                throw new Error(`字段 ${field.key} 必须包含 label、value 和布尔型 secret`);
            }
            ids.add(field.id);
        }
        return { source, path, meta, fields, lines, start, end, eol, body: source.slice(match[0].length) };
    }

    function quote(value) { return JSON.stringify(String(value)); }
    function updateFields(record, fields, changes = {}) {
        fields = fields.map(field => ({ ...field, id: field.id || `f_${crypto.randomUUID().replace(/-/g, "")}` }));
        const block = fields.flatMap(field => [
            `  - key: ${quote(field.key)}`,
            `    id: ${quote(field.id)}`,
            `    label: ${quote(field.label)}`,
            `    value: ${quote(field.value)}`,
            `    secret: ${field.secret ? "true" : "false"}`,
            ...(field.extraLines || []),
            ""
        ]);
        const date = localDate();
        const lines = [...record.lines.slice(0, record.start + 1), ...block, ...record.lines.slice(record.end)].map(line => {
            if (changes.title !== undefined && /^title:/.test(line)) return `title: ${quote(changes.title)}`;
            if (changes.category !== undefined && /^category:/.test(line)) return `category: ${quote(changes.category)}`;
            if (/^updated:/.test(line)) return `updated: ${quote(date)}`;
            return line;
        });
        if (changes.category !== undefined && !lines.some(line => /^category:/.test(line))) {
            lines.splice(lines.findIndex(line => /^fields:/.test(line)), 0, `category: ${quote(changes.category)}`);
        }
        if (changes.icon !== undefined) {
            const index = lines.findIndex(line => /^icon:/.test(line));
            if (!changes.icon && index >= 0) lines.splice(index, 1);
            else if (changes.icon && index >= 0) lines[index] = `icon: ${quote(changes.icon)}`;
            else if (changes.icon) lines.splice(lines.findIndex(line => /^fields:/.test(line)), 0, `icon: ${quote(changes.icon)}`);
        }
        const header = lines.join(record.eol);
        const next = `---${record.eol}${header}${record.eol}---${record.eol}${changes.body ?? record.body}`;
        parse(next, record.path);
        return next;
    }

    function create({ id, title, category, updated, fields, body }) {
        if (!ID.test(id) || !title.trim()) throw new Error("CSV 中的 id 或 title 无效");
        const header = [
            "---", "schema_version: 1", `id: ${quote(id)}`, `title: ${quote(title)}`,
            `category: ${quote(category)}`, `updated: ${quote(updated || localDate())}`, "", "fields:"
        ];
        const stub = `${header.join("\n")}\n---\n${body || ""}`;
        return updateFields(parse(stub, []), fields);
    }

    const FORMULA = /^[\s]*[=+\-@＝＋－＠]/;
    function csvCell(value) {
        const raw = String(value ?? "");
        const safe = FORMULA.test(raw) ? `\t${raw}` : raw;
        return `"${safe.replace(/"/g, '""')}"`;
    }
    function unguard(value) {
        return value.startsWith("\t") && FORMULA.test(value.slice(1)) ? value.slice(1) : value;
    }
    function exportCSV(records) {
        const rows = [CSV_COLUMNS];
        for (const record of records) {
            const fields = record.fields.length ? record.fields : [null];
            fields.forEach((field, index) => rows.push([
                record.meta.id, record.meta.title, record.path.slice(0, -1).join("/") || "uncategorized", record.meta.updated || "",
                field?.key || "", field?.label || "", field?.value || "", field ? String(field.secret) : "",
                field ? String(index) : "", record.body, field?.id || ""
            ]));
        }
        return rows.map(row => row.map(csvCell).join(",")).join("\r\n") + "\r\n";
    }

    function readCSV(text) {
        const rows = [];
        let row = [], value = "", quoted = false;
        const input = text.replace(/^\uFEFF/, "");
        for (let i = 0; i < input.length; i++) {
            const ch = input[i];
            if (quoted) {
                if (ch === '"' && input[i + 1] === '"') { value += '"'; i++; }
                else if (ch === '"') quoted = false;
                else value += ch;
            } else if (ch === '"') quoted = true;
            else if (ch === ",") { row.push(value); value = ""; }
            else if (ch === "\n") { row.push(value.replace(/\r$/, "")); rows.push(row); row = []; value = ""; }
            else value += ch;
        }
        if (quoted) throw new Error("CSV 引号未闭合");
        if (value || row.length) { row.push(value); rows.push(row); }
        const columns = rows.shift();
        if (!columns) throw new Error("CSV 为空");
        return { columns, rows: rows.filter(row => row.some(Boolean)) };
    }

    function parseCSV(text) {
        const parsed = readCSV(text);
        const columns = parsed.columns.map(name => name.trim().toLowerCase());
        if (CSV_COLUMNS.filter(name => name !== "field_id").some(name => !columns.includes(name))) throw new Error("CSV 缺少必需列");
        return parsed.rows.map(row => Object.fromEntries(columns.map((name, i) => [name, unguard(row[i] ?? "")])));
    }

    function parseGoogleCSV(text) {
        const { columns, rows } = readCSV(text);
        const names = columns.map(name => name.trim().toLowerCase());
        if (!["url", "username", "password"].every(name => names.includes(name))) {
            throw new Error("Google CSV 缺少 url、username 或 password 列");
        }
        return rows.map(row => Object.fromEntries(["name", "url", "username", "password", "note"].map(name => [
            name, names.includes(name) ? row[names.indexOf(name)] ?? "" : ""
        ])));
    }

    function csvFormat(text) {
        const names = readCSV(text).columns.map(name => name.trim().toLowerCase());
        if (CSV_COLUMNS.filter(name => name !== "field_id").every(name => names.includes(name))) return "vault";
        if (["url", "username", "password"].every(name => names.includes(name))) return "google";
        throw new Error("CSV 表头不属于密码库或 Google 密码管理器格式");
    }

    return { parse, updateFields, create, exportCSV, parseCSV, parseGoogleCSV, csvFormat, ID, KEY };
})();
if (typeof module !== "undefined") module.exports = VaultData;
