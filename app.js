let root = null;
let records = [];
let busy = false;
let editing = false;
let layoutOrder = [];
let layoutHandle = null;
let layoutSource = null;
let layoutWarning = "";
const expandedCards = new Set();
const categoryFolders = new Set();
const KEY_PRESETS = { url: "网址", username: "用户名", password: "密码", email: "邮箱", phone: "电话", recovery_code: "恢复码" };
let activeCardDrag = null;
const $ = id => document.getElementById(id);
const status = $("status");
const cards = $("cards");
const setStatus = message => { status.textContent = message; };
const errorStatus = error => { setStatus(`${error.name || "Error"}: ${error.message || "操作失败"}`); };
const categoryOf = record => record.path.slice(0, -1).join("/") || "未分类";
function validCategory(category) {
    return category && category.split("/").every(part => part && part !== "." && part !== ".." &&
        !part.startsWith(".") && !/[\\:*?"<>|\r\n]/.test(part) && !["Attachments", "Exports"].includes(part));
}
const BRAND_DOMAINS = {
    "steampowered.com": "steam", "steamcommunity.com": "steam", "github.com": "github",
    "google.com": "google", "gmail.com": "gmail", "youtube.com": "youtube",
    "discord.com": "discord", "reddit.com": "reddit", "instagram.com": "instagram",
    "facebook.com": "facebook", "x.com": "x", "twitter.com": "x",
    "microsoft.com": "microsoft", "live.com": "microsoft", "outlook.com": "microsoftoutlook",
    "apple.com": "apple", "icloud.com": "icloud", "amazon.com": "amazon",
    "netflix.com": "netflix", "spotify.com": "spotify", "epicgames.com": "epicgames",
    "paypal.com": "paypal", "adobe.com": "adobe", "dropbox.com": "dropbox",
    "linkedin.com": "linkedin", "bilibili.com": "bilibili", "baidu.com": "baidu",
    "qq.com": "tencentqq", "wechat.com": "wechat", "tiktok.com": "tiktok",
    "openai.com": "openai", "chatgpt.com": "openai", "notion.so": "notion",
    "slack.com": "slack"
};
const BRAND_PACKAGES = {
    "com.facebook.katana": "facebook", "com.facebook.lite": "facebook",
    "com.instagram.android": "instagram", "com.google.android.youtube": "youtube",
    "com.google.android.gm": "gmail", "com.google.android.apps.docs": "googledrive",
    "com.discord": "discord", "com.reddit.frontpage": "reddit",
    "com.spotify.music": "spotify", "com.netflix.mediaclient": "netflix",
    "com.valvesoftware.android.steam.community": "steam", "com.twitter.android": "x",
    "com.microsoft.office.outlook": "microsoftoutlook", "com.whatsapp": "whatsapp"
};

function knownBrand(slug) { return Object.hasOwn(BRAND_DATA, slug) ? slug : null; }
function normalizedBrand(text) { return String(text || "").toLowerCase().normalize("NFKD").replace(/[\u0300-\u036f]/g, "").replace(/[^a-z0-9]/g, ""); }
const BRAND_TITLES = new Map(Object.entries(BRAND_DATA).map(([slug, data]) => [normalizedBrand(data.title), slug]));

function resolveBrand(record) {
    const p = record.parsed;
    const manual = String(p.meta.icon || "").trim();
    if (/^custom\/[a-zA-Z0-9_-]+\.svg$/.test(manual)) return { path: `./assets/custom-icons/${manual.slice(7)}`, hex: null };
    if (manual) {
        const slug = knownBrand(manual.toLowerCase());
        return slug ? { path: `./assets/simple-icons/icons/${slug}.svg`, hex: BRAND_DATA[slug].hex } : null;
    }
    const url = p.fields.find(item => item.key.toLowerCase() === "url")?.value;
    let host = "";
    try { host = new URL(url).hostname.toLowerCase().replace(/^www\./, ""); } catch { /* Try other metadata. */ }
    let slug = Object.entries(BRAND_DOMAINS).find(([domain]) => host === domain || host.endsWith(`.${domain}`))?.[1];
    if (!knownBrand(slug) && host) {
        const parts = host.split(".");
        slug = knownBrand(parts.at(-2) === "co" && parts.length > 2 ? parts.at(-3) : parts.at(-2));
    }
    if (!knownBrand(slug)) {
        const packageValue = p.fields.find(item => /^(package|package_name|packageid|android_package|android_package_name|androidpackage|app_package|packagename)$/i.test(item.key))?.value || p.meta.package || "";
        const packageName = String(packageValue).toLowerCase().trim();
        slug = BRAND_PACKAGES[packageName] || null;
        if (!knownBrand(slug)) slug = packageName.split(".").map(knownBrand).find(Boolean);
    }
    if (!knownBrand(slug)) {
        const title = normalizedBrand(p.meta.title);
        slug = BRAND_TITLES.get(title) || knownBrand(title);
    }
    return knownBrand(slug) ? { path: `./assets/simple-icons/icons/${slug}.svg`, hex: BRAND_DATA[slug].hex } : null;
}

function brandPath(record) {
    return resolveBrand(record)?.path || null;
}

function brandIcon(record) {
    const tile = document.createElement("div");
    tile.className = "brand-icon";
    let hash = 2166136261;
    for (const character of String(record.parsed.meta.id)) hash = Math.imul(hash ^ character.codePointAt(0), 16777619) >>> 0;
    const brand = resolveBrand(record);
    if (brand?.hex) {
        const rgb = [0, 2, 4].map(index => parseInt(brand.hex.slice(index, index + 2), 16));
        const max = Math.max(...rgb), min = Math.min(...rgb);
        const delta = max - min;
        let hue = 0;
        if (delta) {
            if (max === rgb[0]) hue = (rgb[1] - rgb[2]) / delta;
            else if (max === rgb[1]) hue = (rgb[2] - rgb[0]) / delta + 2;
            else hue = (rgb[0] - rgb[1]) / delta + 4;
        }
        tile.style.backgroundColor = `hsl(${((hue * 60) + 360) % 360} 32% 24%)`;
        tile.dataset.brandHex = brand.hex;
    } else tile.style.backgroundColor = `hsl(${hash % 360} 35% 26%)`;
    const fallback = document.createElement("span");
    fallback.className = "brand-fallback";
    fallback.textContent = Array.from(String(record.parsed.meta.title).trim())[0]?.toUpperCase() || "?";
    if (brand) {
        const image = document.createElement("img");
        image.src = brand.path;
        image.alt = "";
        image.addEventListener("error", () => { image.remove(); tile.append(fallback); }, { once: true });
        tile.append(image);
    } else tile.append(fallback);
    return tile;
}

function iconButton(icon, label) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "icon-button";
    button.title = label;
    button.setAttribute("aria-label", label);
    const image = document.createElement("img");
    image.src = `./assets/ui/${icon}.svg`;
    image.alt = "";
    button.append(image);
    return button;
}

function sortRecords() {
    const positions = new Map(layoutOrder.map((id, index) => [id, index]));
    records.sort((a, b) => {
        const left = positions.get(a.parsed.meta.id) ?? Number.MAX_SAFE_INTEGER;
        const right = positions.get(b.parsed.meta.id) ?? Number.MAX_SAFE_INTEGER;
        return left - right || String(a.parsed.meta.title).localeCompare(String(b.parsed.meta.title), "zh-CN");
    });
}

async function loadLayout() {
    layoutOrder = [];
    layoutHandle = null;
    layoutSource = null;
    layoutWarning = "";
    try {
        const handle = await root.getFileHandle("layout.json");
        const source = await (await handle.getFile()).text();
        const parsed = JSON.parse(source);
        if (parsed.schema_version !== 1 || !Array.isArray(parsed.order) ||
            parsed.order.some(id => typeof id !== "string") || new Set(parsed.order).size !== parsed.order.length) {
            throw new Error("layout.json 格式无效");
        }
        layoutOrder = parsed.order;
        layoutHandle = handle;
        layoutSource = source;
    } catch (error) {
        if (error.name !== "NotFoundError") layoutWarning = `${error.message}；排序写入已停用。`;
    }
}

async function saveLayout(order) {
    if (!root || layoutWarning) throw new Error(layoutWarning || "密码库未打开");
    if (order.length !== records.length || new Set(order).size !== order.length) throw new Error("排序列表与当前记录不一致");
    if (layoutHandle) {
        const current = await (await layoutHandle.getFile()).text();
        if (current !== layoutSource) throw new Error("layout.json 已在其他程序中修改，请重新打开密码库");
    } else {
        try { await root.getFileHandle("layout.json"); throw new Error("layout.json 刚被其他程序创建，请重新打开密码库"); }
        catch (error) { if (error.name !== "NotFoundError") throw error; }
    }
    const handle = layoutHandle || await root.getFileHandle("layout.json", { create: true });
    const source = JSON.stringify({ schema_version: 1, order }, null, 2) + "\n";
    const writable = await handle.createWritable();
    try { await writable.write(source); await writable.close(); }
    catch (error) { await writable.abort().catch(() => {}); throw error; }
    layoutOrder = order;
    layoutHandle = handle;
    layoutSource = source;
    sortRecords();
    render();
    setStatus("卡片顺序已保存到加密卷内的 layout.json。");
}

function bindCardDrag(card, handle) {
    handle.addEventListener("pointerdown", event => {
        if (event.pointerType === "mouse" && event.button !== 0) return;
        if (busy || editing || activeCardDrag) return;
        if ($("search").value.trim() || $("category").value) {
            setStatus("请先清除搜索和分类筛选，再拖动卡片排序。");
            return;
        }
        event.preventDefault();
        const initial = [...cards.children].map(item => item.dataset.id);
        const startBox = card.getBoundingClientRect();
        const state = { id: event.pointerId, x: event.clientX, y: event.clientY,
            offsetX: event.clientX - startBox.left, offsetY: event.clientY - startBox.top,
            initial, active: false, placeholder: null };
        activeCardDrag = state;
        const cleanup = () => {
            clearTimeout(state.timer);
            document.removeEventListener("pointermove", move);
            document.removeEventListener("pointerup", up);
            document.removeEventListener("pointercancel", cancel);
            if (activeCardDrag === state) activeCardDrag = null;
        };
        const placeFloatingCard = pointer => {
            card.style.left = `${pointer.clientX - state.offsetX}px`;
            card.style.top = `${pointer.clientY - state.offsetY}px`;
        };
        const activate = () => {
            if (activeCardDrag !== state) return;
            state.active = true;
            const placeholder = document.createElement("div");
            placeholder.className = "card-placeholder";
            placeholder.dataset.id = card.dataset.id;
            placeholder.style.height = `${startBox.height}px`;
            state.placeholder = placeholder;
            card.replaceWith(placeholder);
            card.classList.add("dragging");
            Object.assign(card.style, { position: "fixed", width: `${startBox.width}px`,
                height: `${startBox.height}px`, margin: "0", pointerEvents: "none", zIndex: "1000" });
            document.body.append(card);
            placeFloatingCard({ clientX: state.x, clientY: state.y });
        };
        const move = pointer => {
            if (pointer.pointerId !== state.id) return;
            if (!state.active) {
                if (Math.hypot(pointer.clientX - state.x, pointer.clientY - state.y) > 10) cleanup();
                return;
            }
            pointer.preventDefault();
            placeFloatingCard(pointer);
            for (const target of cards.children) {
                if (target === state.placeholder) continue;
                const box = target.getBoundingClientRect();
                if (pointer.clientX < box.left || pointer.clientX > box.right || pointer.clientY < box.top || pointer.clientY > box.bottom) continue;
                const before = pointer.clientX < box.left + box.width / 2;
                const next = before ? target : target.nextSibling;
                if (next === state.placeholder || (!before && target === state.placeholder.previousSibling)) break;
                const oldBoxes = new Map([...cards.children].map(item => [item, item.getBoundingClientRect()]));
                cards.insertBefore(state.placeholder, next);
                for (const item of cards.children) {
                    if (item === state.placeholder) continue;
                    const old = oldBoxes.get(item), current = item.getBoundingClientRect();
                    const dx = old.left - current.left, dy = old.top - current.top;
                    if (dx || dy) item.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "translate(0, 0)" }],
                        { duration: 180, easing: "ease-out" });
                }
                break;
            }
        };
        const finish = async cancelled => {
            cleanup();
            if (!state.active) return;
            const placeholder = state.placeholder;
            if (cancelled) {
                const byId = new Map([...cards.children].map(item => [item.dataset.id, item]));
                for (const id of initial) cards.append(byId.get(id));
            }
            placeholder.replaceWith(card);
            card.classList.remove("dragging");
            for (const name of ["position", "width", "height", "margin", "pointerEvents", "zIndex", "left", "top"]) card.style[name] = "";
            if (cancelled) return;
            const order = [...cards.children].map(item => item.dataset.id);
            if (order.every((id, index) => id === initial[index])) return;
            busy = true;
            try { await saveLayout(order); }
            catch (error) { errorStatus(error); render(); }
            finally { busy = false; }
        };
        const up = pointer => { if (pointer.pointerId === state.id) void finish(false); };
        const cancel = pointer => { if (pointer.pointerId === state.id) void finish(true); };
        document.addEventListener("pointermove", move);
        document.addEventListener("pointerup", up);
        document.addEventListener("pointercancel", cancel);
        state.timer = setTimeout(activate, 180);
    });
}

function setEnabled(ready) {
    for (const id of ["search", "category", "import", "export", "add-record"]) $(id).disabled = !ready;
}

function updateCategories() {
    const categories = [...new Set([...categoryFolders, ...records.map(categoryOf)])].sort();
    const chosen = $("category").value;
    $("category").replaceChildren(new Option("全部分类", ""), ...categories.map(name => new Option(name, name)));
    if (categories.includes(chosen)) $("category").value = chosen;
}

async function scan(directory, path = [], found = [], warnings = []) {
    for await (const [name, handle] of directory.entries()) {
        if (handle.kind === "directory") {
            if (["Attachments", "Exports"].includes(name) || name.startsWith(".")) continue;
            categoryFolders.add([...path, name].join("/"));
            await scan(handle, [...path, name], found, warnings);
        } else if (/\.md$/i.test(name)) {
            try {
                const file = await handle.getFile();
                if (file.size > 2_000_000) throw new Error("文件超过 2 MB");
                const source = await file.text();
                const filePath = [...path, name];
                const parsed = VaultData.parse(source, filePath);
                found.push({ handle, source, parsed, path: filePath });
            } catch (error) {
                warnings.push(`${[...path, name].join("/")}: ${error.message}`);
            }
        }
    }
    return { found, warnings };
}

async function refresh() {
    if (!root) return;
    categoryFolders.clear();
    const { found, warnings } = await scan(root);
    const ids = new Set();
    records = found.filter(record => {
        const id = record.parsed.meta.id;
        if (ids.has(id)) { warnings.push(`重复的 id: ${id}`); return false; }
        ids.add(id);
        return true;
    });
    sortRecords();
    updateCategories();
    render();
    setStatus(`已读取 ${records.length} 条记录。${warnings.length ? `跳过 ${warnings.length} 个文件：${warnings.slice(0, 2).join("；")}` : ""}${layoutWarning}`);
}

function section(body, heading) {
    const marker = new RegExp(`^##[ \\t]+${heading}[ \\t]*$`, "m");
    const match = marker.exec(body);
    if (!match) return "";
    const after = body.slice(match.index + match[0].length).replace(/^\r?\n/, "");
    const next = after.search(/^##[ \t]+/m);
    return (next < 0 ? after : after.slice(0, next)).trim();
}

function visibleRecords() {
    const query = $("search").value.trim().toLocaleLowerCase();
    const category = $("category").value;
    return records.filter(record => {
        if (category && categoryOf(record) !== category) return false;
        if (!query) return true;
        const p = record.parsed;
        const haystack = [p.meta.title, categoryOf(record), p.body,
            ...p.fields.flatMap(field => [field.key, field.label, ...(field.secret ? [] : [field.value])])].join("\n").toLocaleLowerCase();
        return haystack.includes(query);
    });
}

function render() {
    cards.replaceChildren();
    const shown = visibleRecords();
    $("empty").hidden = shown.length > 0;
    if (root && !shown.length) $("empty").textContent = records.length ? "没有匹配的记录。" : "这个目录里没有符合 schema_version: 1 的记录。";
    for (const record of shown) cards.append(renderCard(record));
}

function fieldRow(record, field, index) {
    const row = document.createElement("div");
    row.className = "field vault-field";
    const grip = document.createElement("span");
    grip.className = "field-grip";
    grip.draggable = true;
    grip.title = "拖动调整字段顺序";
    grip.setAttribute("aria-label", "拖动字段排序");
    const label = document.createElement("span");
    label.className = "field-label";
    label.textContent = field.label || field.key || "未设置 key";
    label.title = "双击编辑字段；键盘按 F2";
    label.tabIndex = 0;
    label.addEventListener("dblclick", event => { event.stopPropagation(); editField(record, row, index); });
    label.addEventListener("keydown", event => { if (event.key === "F2" || event.key === "Enter") { event.preventDefault(); editField(record, row, index); } });
    let safeUrl = null;
    if (field.key.toLowerCase() === "url" && !field.secret) {
        try {
            const candidate = new URL(field.value);
            if (["http:", "https:"].includes(candidate.protocol)) safeUrl = candidate.href;
        } catch { /* An invalid URL remains plain text. */ }
    }
    const value = document.createElement(safeUrl ? "a" : "span");
    value.className = safeUrl ? "field-value url-link" : "field-value";
    value.textContent = field.secret && field.value ? "••••••••" : field.value || "未设置值";
    if (!field.value) value.classList.add("field-placeholder");
    let openTimer = null;
    if (safeUrl) {
        value.href = safeUrl; value.target = "_blank"; value.rel = "noopener noreferrer";
        value.addEventListener("click", event => {
            if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
            event.preventDefault();
            if (event.detail > 1) return;
            clearTimeout(openTimer);
            openTimer = setTimeout(() => window.open(safeUrl, "_blank", "noopener,noreferrer"), 240);
        });
    }
    value.tabIndex = 0;
    value.title = "双击编辑字段；键盘按 F2";
    value.setAttribute("aria-label", `${field.label}，按 F2 编辑字段`);
    value.addEventListener("dblclick", event => {
        clearTimeout(openTimer);
        event.preventDefault(); event.stopPropagation(); editField(record, row, index);
    });
    value.addEventListener("keydown", event => {
        if (event.key === "F2" || (!safeUrl && event.key === "Enter")) {
            event.preventDefault(); editField(record, row, index);
        }
    });
    const actions = document.createElement("div");
    actions.className = "field-actions";
    const copy = iconButton("copy", `复制${field.label}`);
    copy.addEventListener("click", async () => {
        try {
            if (!navigator.clipboard?.writeText) throw new Error("当前浏览器不支持剪贴板写入");
            await navigator.clipboard.writeText(field.value);
            setStatus(`已复制“${field.label}”到剪贴板。`);
        } catch (error) { errorStatus(error); }
    });
    actions.append(copy);
    if (field.secret) {
        const reveal = iconButton("eye", `显示${field.label}`);
        reveal.addEventListener("click", () => {
            const shown = reveal.dataset.visible === "true";
            value.textContent = shown ? "••••••••" : field.value;
            reveal.dataset.visible = String(!shown);
            reveal.querySelector("img").src = `./assets/ui/${shown ? "eye" : "eye-off"}.svg`;
            reveal.title = `${shown ? "显示" : "隐藏"}${field.label}`;
            reveal.setAttribute("aria-label", reveal.title);
        });
        actions.append(reveal);
    }
    row.append(grip, label, value, actions);
    row.addEventListener("dragstart", event => {
        if (event.target !== grip) { event.preventDefault(); return; }
        event.dataTransfer.setData("text/plain", JSON.stringify({ recordId: record.parsed.meta.id, fieldId: field.id }));
        event.dataTransfer.effectAllowed = "move";
    });
    row.addEventListener("dragover", event => { event.preventDefault(); event.dataTransfer.dropEffect = "move"; });
    row.addEventListener("drop", async event => {
        event.preventDefault();
        if (busy || editing) return;
        try {
            const from = JSON.parse(event.dataTransfer.getData("text/plain"));
            if (from.recordId !== record.parsed.meta.id || from.fieldId === field.id) return;
            const fields = record.parsed.fields.map(item => ({ ...item }));
            const origin = fields.findIndex(item => item.id === from.fieldId);
            if (origin < 0) return;
            fields.splice(index, 0, fields.splice(origin, 1)[0]);
            await saveRecord(record, fields);
        } catch (error) { errorStatus(error); }
    });
    return row;
}

function renderCard(record) {
    const p = record.parsed;
    const card = document.createElement("article");
    card.className = "card";
    card.dataset.id = p.meta.id;
    const header = document.createElement("div");
    header.className = "card-header";
    const heading = document.createElement("div");
    heading.className = "card-heading";
    const category = document.createElement("p");
    category.className = "card-category";
    category.textContent = categoryOf(record);
    const title = document.createElement("button");
    title.className = "card-title";
    title.type = "button";
    title.textContent = p.meta.title;
    title.title = "编辑卡片（双击；键盘按 Enter 或 F2）";
    title.setAttribute("aria-label", `编辑卡片 ${p.meta.title}`);
    title.addEventListener("dblclick", () => editDetails(record));
    title.addEventListener("click", event => { if (event.detail === 0) editDetails(record); });
    title.addEventListener("keydown", event => { if (event.key === "F2") { event.preventDefault(); editDetails(record); } });
    heading.append(title, category);
    const drag = document.createElement("button");
    drag.type = "button";
    drag.className = "card-drag";
    drag.title = "长按拖动卡片排序";
    drag.setAttribute("aria-label", `拖动 ${p.meta.title} 排序`);
    const shadow = document.createElement("span");
    shadow.className = "card-drag-shadow";
    const fold = document.createElement("span");
    fold.className = "card-drag-fold";
    shadow.append(fold);
    drag.append(shadow);
    bindCardDrag(card, drag);
    header.append(brandIcon(record), heading);
    const fields = document.createElement("div");
    fields.className = "card-body";
    let expanded = expandedCards.has(p.meta.id);
    card.classList.toggle("expanded", expanded);
    const drawFields = () => {
        fields.replaceChildren();
        p.fields.slice(0, expanded ? undefined : 3).forEach((field, index) => fields.append(fieldRow(record, field, index)));
    };
    drawFields();
    const more = iconButton("chevron-up", expanded ? "收起字段" : `展开其余 ${Math.max(0, p.fields.length - 3)} 个字段`);
    more.className = "more-fields";
    more.setAttribute("aria-expanded", String(expanded));
    const count = document.createElement("span");
    count.textContent = expanded ? "" : `+${Math.max(0, p.fields.length - 3)}`;
    more.append(count);
    more.hidden = p.fields.length <= 3;
    more.addEventListener("click", () => {
        expanded = !expanded;
        if (expanded) expandedCards.add(p.meta.id);
        else expandedCards.delete(p.meta.id);
        card.classList.toggle("expanded", expanded);
        drawFields();
        count.textContent = expanded ? "" : `+${p.fields.length - 3}`;
        more.title = expanded ? "收起字段" : `展开其余 ${p.fields.length - 3} 个字段`;
        more.setAttribute("aria-label", more.title);
        more.setAttribute("aria-expanded", String(expanded));
    });
    const notes = section(p.body, "备注");
    let summary = null;
    if (notes) {
        summary = document.createElement("p");
        summary.className = "card-summary";
        summary.textContent = notes;
    }
    const footer = document.createElement("div");
    footer.className = "card-footer";
    const add = document.createElement("button");
    add.type = "button";
    add.className = "field-add";
    add.textContent = "+";
    add.title = "新增字段";
    add.setAttribute("aria-label", "新增字段");
    add.addEventListener("click", () => editField(record, null, p.fields.length));
    footer.append(add);
    card.append(header, drag, fields, more);
    if (summary) card.append(summary);
    card.append(footer);
    return card;
}

async function saveRecord(record, fields, changes = {}) {
    if (busy) throw new Error("另一项写入尚未完成，请稍后重试。");
    if (!root) throw new Error("密码库目录未打开。");
    busy = true;
    try {
        const current = await (await record.handle.getFile()).text();
        if (current !== record.source) throw new Error("文件已被其他程序修改。请重新打开密码库后再编辑。");
        const next = VaultData.updateFields(record.parsed, fields, changes);
        const category = changes.category ?? categoryOf(record);
        if (!validCategory(category)) throw new Error("分类目录无效。");
        const moving = category !== categoryOf(record);
        const nextPath = moving ? [...category.split("/"), record.path.at(-1)] : record.path;
        VaultData.parse(next, nextPath);
        let destination = root;
        let destinationCreated = false;
        if (moving) {
            for (const part of category.split("/")) destination = await destination.getDirectoryHandle(part, { create: true });
            try { await destination.getFileHandle(record.path.at(-1)); throw new Error("目标分类中已有同名 Markdown 文件。"); }
            catch (error) { if (error.name !== "NotFoundError") throw error; }
        }
        const handle = moving ? await destination.getFileHandle(record.path.at(-1), { create: true }) : record.handle;
        if (moving) destinationCreated = true;
        try {
            const writable = await handle.createWritable();
            try { await writable.write(next); await writable.close(); }
            catch (error) { await writable.abort().catch(() => {}); throw error; }
            const verified = await (await handle.getFile()).text();
            if (verified !== next) throw new Error("写入后校验失败；编辑内容仍保留在窗口中。");
            if (moving) {
                let oldParent = root;
                for (const part of record.path.slice(0, -1)) oldParent = await oldParent.getDirectoryHandle(part);
                const unchanged = await (await record.handle.getFile()).text();
                if (unchanged !== record.source) throw new Error("移动分类时原文件被外部修改，操作已停止。");
                await oldParent.removeEntry(record.path.at(-1));
                destinationCreated = false;
            }
            record.handle = handle;
            record.path = nextPath;
            record.source = verified;
            record.parsed = VaultData.parse(verified, nextPath);
            categoryFolders.add(category);
        } catch (error) {
            if (destinationCreated) {
                try {
                    const text = await (await handle.getFile()).text();
                    if (text === next || text === "") await destination.removeEntry(record.path.at(-1));
                } catch { /* Keep an unexpected destination file for manual review. */ }
            }
            throw error;
        }
        updateCategories();
        render();
        setStatus(`已保存 ${record.path.join("/")}。`);
    } finally { busy = false; }
}

async function backupRecord(record, reason) {
    if (!root) throw new Error("密码库目录未打开");
    const current = await (await record.handle.getFile()).text();
    if (current !== record.source) throw new Error("文件已被其他程序修改，请重新打开密码库。");
    const trash = await root.getDirectoryHandle(".Trash", { create: true });
    const name = `${reason}-${record.parsed.meta.id}-${Date.now()}-${crypto.randomUUID().slice(0, 8)}.md`;
    const file = await trash.getFileHandle(name, { create: true });
    const writable = await file.createWritable();
    await writable.write(current);
    await writable.close();
    return name;
}

async function deleteRecord(record) {
    if (busy) throw new Error("另一项写入尚未完成，请稍后重试。");
    busy = true;
    try {
        const backup = await backupRecord(record, "record");
        let parent = root;
        for (const part of record.path.slice(0, -1)) parent = await parent.getDirectoryHandle(part);
        await parent.removeEntry(record.path.at(-1));
        records = records.filter(item => item !== record);
        updateCategories();
        render();
        setStatus(`卡片已移除；原文件备份在加密卷 .Trash/${backup}。`);
    } finally { busy = false; }
}

function editField(record, row, index) {
    if (busy || editing) return;
    editing = true;
    const previous = record.parsed.fields[index];
    $("field-key").value = previous?.key || "";
    $("field-key-preset").value = previous?.key && Object.hasOwn(KEY_PRESETS, previous.key) ? previous.key : "custom";
    $("field-key-custom-wrap").hidden = $("field-key-preset").value !== "custom";
    $("field-key-preset").onchange = () => {
        const key = $("field-key-preset").value;
        $("field-key-custom-wrap").hidden = key !== "custom";
        if (key !== "custom") $("field-label").value = KEY_PRESETS[key];
        if (!previous) $("field-secret").checked = key === "password" || key === "recovery_code";
        if (key === "custom") $("field-key").focus();
    };
    $("field-label").value = previous?.label || "";
    $("field-value").value = previous?.value || "";
    $("field-secret").checked = previous?.secret || false;
    $("field-delete").hidden = !previous;
    const dialog = $("field-dialog");
    const errorBox = $("field-error");
    errorBox.hidden = true;
    errorBox.textContent = "";
    let saving = false;
    const showError = error => { errorStatus(error); errorBox.textContent = `${error.name || "Error"}: ${error.message || "保存失败"}`; errorBox.hidden = false; };
    const perform = async action => {
        if (saving) return;
        saving = true;
        for (const id of ["field-save", "field-delete", "field-cancel"]) $(id).disabled = true;
        errorBox.hidden = true;
        try {
            const fields = record.parsed.fields.map(item => ({ ...item }));
            if (action === "delete") {
                await backupRecord(record, "field");
                fields.splice(index, 1);
            } else {
                const field = { ...previous, id: previous?.id || `f_${crypto.randomUUID().replace(/-/g, "")}`,
                    key: $("field-key-preset").value === "custom" ? $("field-key").value.trim() : $("field-key-preset").value,
                    label: $("field-label").value.trim(),
                    value: $("field-value").value, secret: $("field-secret").checked };
                if (!VaultData.KEY.test(field.key) || !field.label) {
                    throw new Error("字段 key 或名称无效。");
                }
                if (previous) fields[index] = field; else fields.push(field);
            }
            await saveRecord(record, fields);
            dialog.close("saved");
        } catch (error) { showError(error); }
        finally {
            saving = false;
            for (const id of ["field-save", "field-delete", "field-cancel"]) $(id).disabled = false;
        }
    };
    $("field-form").onsubmit = event => { event.preventDefault(); void perform("save"); };
    $("field-delete").onclick = () => {
        if (previous && confirm(`删除字段“${previous.label}”？原记录会先备份到加密卷的 .Trash。`)) void perform("delete");
    };
    $("field-cancel").onclick = () => dialog.close("cancel");
    dialog.oncancel = event => { if (saving) event.preventDefault(); };
    dialog.addEventListener("close", () => { editing = false; }, { once: true });
    dialog.showModal();
}

function editDetails(record) {
    if (busy || editing) return;
    editing = true;
    $("detail-title").value = record.parsed.meta.title;
    const available = [...new Set([...categoryFolders, ...records.map(categoryOf), categoryOf(record)])].sort();
    $("detail-category").replaceChildren(...available.map(name => new Option(name, name)), new Option("＋ 新建类别", "__new__"));
    $("detail-category").value = categoryOf(record);
    $("detail-new-category").value = "";
    $("detail-new-category-wrap").hidden = true;
    $("detail-category").onchange = () => {
        const creating = $("detail-category").value === "__new__";
        $("detail-new-category-wrap").hidden = !creating;
        if (creating) $("detail-new-category").focus();
    };
    $("detail-icon").value = String(record.parsed.meta.icon || "");
    $("detail-body").value = record.parsed.body;
    const dialog = $("details");
    const errorBox = $("detail-error");
    errorBox.hidden = true;
    errorBox.textContent = "";
    let saving = false;
    const showError = error => { errorStatus(error); errorBox.textContent = `${error.name || "Error"}: ${error.message || "保存失败"}`; errorBox.hidden = false; };
    const perform = async action => {
        if (saving) return;
        saving = true;
        for (const id of ["detail-save", "detail-delete", "detail-cancel"]) $(id).disabled = true;
        errorBox.hidden = true;
        try {
            if (action === "delete") {
                await deleteRecord(record);
            } else {
                const title = $("detail-title").value.trim();
                const category = ($("detail-category").value === "__new__" ? $("detail-new-category").value : $("detail-category").value).trim().replace(/\\/g, "/");
                if (!title || /[\r\n]/.test(title)) throw new Error("名称不能为空或包含换行。");
                if (!validCategory(category)) throw new Error("分类目录无效。");
                const icon = $("detail-icon").value.trim();
                if (icon && !/^[a-z0-9-]+$/.test(icon) && !/^custom\/[a-zA-Z0-9_-]+\.svg$/.test(icon)) {
                    throw new Error("图标需为 Simple Icons slug 或 custom/文件名.svg");
                }
                await saveRecord(record, record.parsed.fields, { title, category, icon, body: $("detail-body").value });
            }
            dialog.close("saved");
        } catch (error) { showError(error); }
        finally {
            saving = false;
            for (const id of ["detail-save", "detail-delete", "detail-cancel"]) $(id).disabled = false;
        }
    };
    $("details-form").onsubmit = event => { event.preventDefault(); void perform("save"); };
    $("detail-delete").onclick = () => {
        if (confirm(`删除卡片“${record.parsed.meta.title}”？原 MD 会先备份到加密卷的 .Trash，附件不会删除。`)) void perform("delete");
    };
    $("detail-cancel").onclick = () => dialog.close("cancel");
    dialog.oncancel = event => { if (saving) event.preventDefault(); };
    dialog.addEventListener("close", () => { editing = false; }, { once: true });
    dialog.showModal();
}

$("open").addEventListener("click", async () => {
    if (busy || editing) return;
    if (!window.showDirectoryPicker) { setStatus("请使用支持目录选择的 Chrome。"); return; }
    try {
        const chosen = await window.showDirectoryPicker({ id: "mypassword-vault", mode: "readwrite" });
        root = chosen;
        expandedCards.clear();
        $("search").value = "";
        setEnabled(true);
        await loadLayout();
        await refresh();
    } catch (error) { if (error.name !== "AbortError") errorStatus(error); }
});
$("search").addEventListener("input", render);
$("category").addEventListener("change", () => { if (!editing) render(); });

$("add-record").addEventListener("click", async () => {
    if (!root || busy || editing) return;
    busy = true;
    let id = null;
    try {
        const category = $("category").value || "uncategorized";
        id = `record-${Date.now().toString(36)}-${crypto.randomUUID().slice(0, 8)}`;
        const fields = ["url", "username", "password"].map(key => ({
            id: `f_${crypto.randomUUID().replace(/-/g, "")}`, key, label: KEY_PRESETS[key], value: "", secret: key === "password"
        }));
        const content = VaultData.create({ id, title: "新记录", category, fields, body: "\n## 备注\n\n## 附件\n" });
        let directory = root;
        for (const part of category.split("/")) directory = await directory.getDirectoryHandle(part, { create: true });
        const filename = `${id}.md`;
        const file = await directory.getFileHandle(filename, { create: true });
        const writable = await file.createWritable();
        await writable.write(content);
        await writable.close();
        await refresh();
        setStatus(`已创建 ${category}/${filename}。点击卡片标题编辑内容。`);
    } catch (error) { errorStatus(error); }
    finally { busy = false; }
    if (id) {
        const record = records.find(item => item.parsed.meta.id === id);
        if (record) editDetails(record);
    }
});

$("export").addEventListener("click", async () => {
    if (!root || busy || editing) return;
    busy = true;
    try {
        const folder = await root.getDirectoryHandle("Exports", { create: true });
        const name = `records-${Date.now()}-${crypto.randomUUID().slice(0, 8)}.csv`;
        const handle = await folder.getFileHandle(name, { create: true });
        const writable = await handle.createWritable();
        await writable.write(VaultData.exportCSV(records.map(item => ({ ...item.parsed, path: item.path }))));
        await writable.close();
        setStatus(`已导出到加密目录 Exports/${name}（包含明文敏感字段）。`);
    } catch (error) { errorStatus(error); }
    finally { busy = false; }
});

$("import").addEventListener("click", async () => {
    if (!root || busy || editing || !window.showOpenFilePicker) return;
    try {
        const [handle] = await window.showOpenFilePicker({ startIn: root, types: [{ description: "CSV", accept: { "text/csv": [".csv"] } }] });
        const text = await (await handle.getFile()).text();
        const format = VaultData.csvFormat(text);
        const groups = new Map();
        let googleSkipped = 0;
        if (format === "vault") for (const row of VaultData.parseCSV(text)) {
            if (!groups.has(row.id)) groups.set(row.id, { ...row, fields: [] });
            const group = groups.get(row.id);
            if (["title", "category", "updated", "body"].some(key => group[key] !== row[key])) throw new Error(`CSV 的 ${row.id} 各行元数据不一致`);
            if (row.field_key || row.field_label || row.field_value || row.field_secret || row.field_id) {
                if (!["true", "false"].includes(row.field_secret)) throw new Error(`CSV 的 ${row.id} secret 必须是 true 或 false`);
                const order = Number(row.field_order);
                if (!Number.isInteger(order) || order < 0) throw new Error(`CSV 的 ${row.id} 字段顺序无效`);
                group.fields.push({ id: row.field_id || `f_${crypto.randomUUID().replace(/-/g, "")}`,
                    key: row.field_key, label: row.field_label, value: row.field_value,
                    secret: row.field_secret === "true", order });
            }
        }
        if (format === "google") {
            const existing = new Set(records.map(item => {
                const fields = Object.fromEntries(item.parsed.fields.map(field => [field.key, field.value]));
                return `${fields.url || ""}\u001f${fields.username || ""}\u001f${fields.password || ""}`;
            }));
            for (const row of VaultData.parseGoogleCSV(text)) {
                const signature = `${row.url}\u001f${row.username}\u001f${row.password}`;
                if (existing.has(signature)) { googleSkipped++; continue; }
                existing.add(signature);
                const id = `google-${Date.now().toString(36)}-${crypto.randomUUID().slice(0, 8)}`;
                const title = row.name.trim() || row.url.trim() || "Google 导入";
                const fields = [
                    { key: "url", label: "网址", value: row.url, secret: false, order: 0 },
                    { key: "username", label: "用户名", value: row.username, secret: false, order: 1 },
                    { key: "password", label: "密码", value: row.password, secret: true, order: 2 }
                ];
                groups.set(id, { id, title, category: "imported-google", updated: "", body: `\n## 备注\n\n${row.note}\n`, fields });
            }
        }
        busy = true;
        let imported = 0, skipped = googleSkipped;
        const known = new Set(records.map(item => item.parsed.meta.id));
        const prepared = [];
        for (const group of groups.values()) {
            if (known.has(group.id)) { skipped++; continue; }
            if (!group.category || group.category.split("/").some(part =>
                !part || part === "." || part === ".." || /[\\:*?"<>|]/.test(part) ||
                ["Attachments", "Exports"].includes(part))) {
                throw new Error(`分类路径无效：${group.category}`);
            }
            group.fields.sort((a, b) => a.order - b.order);
            const content = VaultData.create(group);
            prepared.push({ group, content });
        }
        for (const { group, content } of prepared) {
            let directory = root;
            for (const part of group.category.split("/")) directory = await directory.getDirectoryHandle(part, { create: true });
            const filename = `${group.id}.md`;
            try { await directory.getFileHandle(filename); skipped++; continue; }
            catch (error) { if (error.name !== "NotFoundError") throw error; }
            const file = await directory.getFileHandle(filename, { create: true });
            const writable = await file.createWritable();
            await writable.write(content);
            await writable.close();
            known.add(group.id);
            imported++;
        }
        await refresh();
        setStatus(`${format === "google" ? "Google" : "密码库"} CSV 导入完成：新增 ${imported} 条，跳过 ${skipped} 条；文件均写入所选目录。${format === "google" ? "原始导出 CSV 请自行安全删除。" : ""}`);
    } catch (error) { if (error.name !== "AbortError") errorStatus(error); }
    finally { busy = false; }
});

$("exit").addEventListener("click", () => {
    if (busy) { setStatus("请等待当前操作完成。"); return; }
    if (editing && !confirm("当前编辑未保存，确定退出吗？")) return;
    root = null;
    records = [];
    expandedCards.clear();
    layoutOrder = [];
    layoutHandle = null;
    layoutSource = null;
    layoutWarning = "";
    editing = false;
    $("search").value = "";
    $("category").replaceChildren(new Option("全部分类", ""));
    setEnabled(false);
    render();
    setStatus("页面已清空。双击 lock.cmd 关闭库窗口并卸载 V:。");
});
render();
