let root = null;
let records = [];
let busy = false;
let editing = false;
let lifecycleState = "Locked";
let layoutOrder = [];
let layoutSource = null;
let layoutWarning = "";
const expandedCards = new Set();
const categoryFolders = new Set();
const KEY_PRESETS = { url: "网址", username: "用户名", password: "密码", email: "邮箱", phone: "电话", recovery_code: "恢复码" };
let activeCardDrag = null;
let cancelCardDrag = null;
const $ = id => document.getElementById(id);
const status = $("status");
const cards = $("cards");
const setStatus = message => { status.textContent = message; };
const errorStatus = error => { setStatus(window.__TAURI__?.core?.invoke
    ? TauriVaultStorage.describeError(error) : `${error.name || "Error"}: ${error.message || "操作失败"}`); };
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

const ASSET_ROOT = document.documentElement.dataset.assetRoot || "./assets";
function knownBrand(slug) { return Object.hasOwn(BRAND_DATA, slug) ? slug : null; }
function normalizedBrand(text) { return String(text || "").toLowerCase().normalize("NFKD").replace(/[\u0300-\u036f]/g, "").replace(/[^a-z0-9]/g, ""); }
const BRAND_TITLES = new Map(Object.entries(BRAND_DATA).map(([slug, data]) => [normalizedBrand(data.title), slug]));

function resolveBrand(record) {
    const p = record.parsed;
    const manual = String(p.meta.icon || "").trim();
    if (/^custom\/[a-zA-Z0-9_-]+\.svg$/.test(manual)) return { path: `${ASSET_ROOT}/custom-icons/${manual.slice(7)}`, hex: null };
    if (manual) {
        const slug = knownBrand(manual.toLowerCase());
        return slug ? { path: `${ASSET_ROOT}/simple-icons/icons/${slug}.svg`, hex: BRAND_DATA[slug].hex } : null;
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
    return knownBrand(slug) ? { path: `${ASSET_ROOT}/simple-icons/icons/${slug}.svg`, hex: BRAND_DATA[slug].hex } : null;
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
    image.src = `${ASSET_ROOT}/ui/${icon}.svg`;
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
    layoutSource = null;
    layoutWarning = "";
    try {
        const source = await root.readLayout();
        if (source === null) return;
        const parsed = JSON.parse(source);
        if (parsed.schema_version !== 1 || !Array.isArray(parsed.order) ||
            parsed.order.some(id => typeof id !== "string") || new Set(parsed.order).size !== parsed.order.length) {
            throw new Error("layout.json 格式无效");
        }
        layoutOrder = parsed.order;
        layoutSource = source;
    } catch (error) {
        layoutWarning = `${error.message}；排序写入已停用。`;
    }
}

async function saveLayout(order) {
    if (lifecycleState === "Locking") throw new Error("正在锁定密码库。");
    if (!root || layoutWarning) throw new Error(layoutWarning || "密码库未打开");
    if (order.length !== records.length || new Set(order).size !== order.length) throw new Error("排序列表与当前记录不一致");
    const source = JSON.stringify({ schema_version: 1, order }, null, 2) + "\n";
    await root.writeLayout(layoutSource, source);
    layoutOrder = order;
    layoutSource = source;
    sortRecords();
    render();
    setStatus("卡片顺序已保存到加密卷内的 layout.json。");
}

function bindCardDrag(card, handle) {
    handle.addEventListener("pointerdown", event => {
        if (event.pointerType === "mouse" && event.button !== 0) return;
        if (busy || editing || activeCardDrag || lifecycleState === "Locking") return;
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
            cancelCardDrag = null;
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
        cancelCardDrag = () => finish(true);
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

async function refresh() {
    if (!root) return;
    categoryFolders.clear();
    const { entries, categories, warnings } = await root.scan();
    for (const category of categories) categoryFolders.add(category);
    const found = [];
    for (const { path, source } of entries) {
        try { found.push({ path, source, parsed: VaultData.parse(source, path) }); }
        catch (error) { warnings.push(`${path.join("/")}: ${error.message}`); }
    }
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
            openTimer = setTimeout(() => {
                if (desktop) void root?.openUrl(safeUrl).catch(errorStatus);
                else window.open(safeUrl, "_blank", "noopener,noreferrer");
            }, 240);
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
            reveal.querySelector("img").src = `${ASSET_ROOT}/ui/${shown ? "eye" : "eye-off"}.svg`;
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
    if (lifecycleState === "Locking") throw new Error("正在锁定密码库。");
    if (busy) throw new Error("另一项写入尚未完成，请稍后重试。");
    if (!root) throw new Error("密码库目录未打开。");
    busy = true;
    try {
        const current = await root.readRecord(record.path);
        if (current !== record.source) throw new Error("文件已被其他程序修改。请重新打开密码库后再编辑。");
        const next = VaultData.updateFields(record.parsed, fields, changes);
        const category = changes.category ?? categoryOf(record);
        if (!validCategory(category)) throw new Error("分类目录无效。");
        const moving = category !== categoryOf(record);
        const nextPath = moving ? [...category.split("/"), record.path.at(-1)] : record.path;
        VaultData.parse(next, nextPath);
        const verified = moving
            ? await root.moveRecord(record.path, nextPath, record.source, next)
            : await root.writeRecord(record.path, record.source, next);
        record.path = nextPath;
        record.source = verified;
        record.parsed = VaultData.parse(verified, nextPath);
        categoryFolders.add(category);
        updateCategories();
        render();
        setStatus(`已保存 ${record.path.join("/")}。`);
    } finally { busy = false; }
}

async function backupRecord(record, reason) {
    if (lifecycleState === "Locking") throw new Error("正在锁定密码库。");
    if (!root) throw new Error("密码库目录未打开");
    return root.backupRecord(record.path, record.source, reason, record.parsed.meta.id);
}

async function deleteRecord(record) {
    if (lifecycleState === "Locking") throw new Error("正在锁定密码库。");
    if (busy) throw new Error("另一项写入尚未完成，请稍后重试。");
    busy = true;
    try {
        const backup = await root.deleteRecord(record.path, record.source, record.parsed.meta.id);
        records = records.filter(item => item !== record);
        updateCategories();
        render();
        setStatus(`卡片已移除；原文件备份在加密卷 .Trash/${backup}。`);
    } finally { busy = false; }
}

function editField(record, row, index) {
    if (busy || editing || lifecycleState === "Locking") return;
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
    if (busy || editing || lifecycleState === "Locking") return;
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

const desktop = Boolean(window.__TAURI__?.core?.invoke);
let configuredSettings = null;
let openStage = null;
let vaultLoaded = false;
const showHome = () => {
    if (!desktop) return;
    $("home-view").hidden = false;
    $("vault-view").hidden = true;
    document.body.dataset.view = "home";
};
const showVault = () => {
    if (!desktop || !root || !vaultLoaded) return;
    $("home-view").hidden = true;
    $("vault-view").hidden = false;
    document.body.dataset.view = "vault";
};
const showBlank = () => {
    if (!desktop) return;
    $("home-view").hidden = true;
    $("vault-view").hidden = true;
    document.body.dataset.view = "home";
};
const clearPath = () => { $("vault-path").textContent = ""; $("vault-path").title = ""; $("vault-path").hidden = true; };
const hasUnmountPending = () => TauriVaultStorage.unmountPending();
const showPath = path => {
    if (!desktop || !path) return;
    $("vault-path").textContent = path;
    $("vault-path").title = path;
    $("vault-path").hidden = false;
};
function showUnmountFailure(error) {
    lifecycleState = "UnmountFailed";
    showBlank();
    $("pending-unmount").hidden = true;
    $("home-open").disabled = true;
    $("settings-open").disabled = true;
    const message = TauriVaultStorage.describeError(error);
    const advice = /身份|核实|挂载结果|容器/.test(message)
        ? "请在 VeraCrypt 核实该盘符，必要时手动卸载，然后重试。"
        : "请检查占用该卷的其他程序，然后重试。";
    $("lock-error-message").textContent = `${message} ${advice}`;
    if (!$("lock-error-dialog").open) $("lock-error-dialog").showModal();
}
function showPendingHome() {
    showHome();
    $("pending-unmount-message").textContent = $("lock-error-message").textContent;
    $("pending-unmount").hidden = false;
    $("home-open").disabled = true;
    $("settings-open").disabled = true;
}
$("lock-error-dialog").addEventListener("cancel", event => event.preventDefault());
function updateSettingsForm() { $("managed-settings").hidden = $("setting-mode").value !== "managed"; }
$("setting-mode").addEventListener("change", updateSettingsForm);
for (let code = 68; code <= 90; code++) {
    const letter = String.fromCharCode(code);
    $("setting-letter").add(new Option(`${letter}:`, letter));
}
function openSettings() {
    if (busy || root || ["Locking", "UnmountPending", "UnmountFailed"].includes(lifecycleState)) return;
    const value = configuredSettings || {};
    $("setting-mode").value = value.mode || "manual";
    $("setting-exe").value = value.veracrypt_path || "";
    $("setting-container").value = value.container_path || "";
    $("setting-letter").value = value.mount_letter || "X";
    $("setting-directory").value = value.vault_directory || "mypassword";
    $("settings-error").hidden = true;
    updateSettingsForm();
    $("settings-cancel").hidden = !configuredSettings?.mode;
    $("settings-dialog").showModal();
}
$("settings-open").addEventListener("click", openSettings);
$("settings-cancel").addEventListener("click", () => $("settings-dialog").close());
$("settings-dialog").addEventListener("cancel", event => { if (!configuredSettings?.mode) event.preventDefault(); });
for (const [button, input, pick] of [
    ["setting-exe-pick", "setting-exe", () => TauriVaultStorage.pickProgram()],
    ["setting-container-pick", "setting-container", () => TauriVaultStorage.pickContainer()]
]) {
    $(button).addEventListener("click", async () => {
        try { const path = await pick(); if (path) $(input).value = path; }
        catch (error) { $("settings-error").textContent = error.message || "选择文件失败。"; $("settings-error").hidden = false; }
    });
}
$("settings-form").addEventListener("submit", async event => {
    event.preventDefault();
    if (["UnmountPending", "UnmountFailed"].includes(lifecycleState)) {
        $("settings-error").textContent = "请先完成加密卷卸载。";
        $("settings-error").hidden = false;
        return;
    }
    const settings = {
        schema_version: 1,
        mode: $("setting-mode").value,
        veracrypt_path: $("setting-exe").value.trim(),
        container_path: $("setting-container").value.trim(),
        mount_letter: $("setting-letter").value,
        vault_directory: $("setting-directory").value.trim()
    };
    $("settings-save").disabled = true;
    busy = true;
    try {
        await TauriVaultStorage.saveSettings(settings);
        configuredSettings = settings;
        $("settings-dialog").close();
    } catch (error) {
        $("settings-error").textContent = TauriVaultStorage.describeError(error);
        $("settings-error").hidden = false;
    } finally { busy = false; $("settings-save").disabled = false; }
});
if (!desktop) {
    $("home-view").hidden = true;
    $("vault-view").hidden = false;
    document.body.dataset.view = "vault";
    $("open").textContent = "打开密码库";
    $("exit").textContent = "退出";
} else {
    $("open").hidden = true;
    $("open-error-close").addEventListener("click", () => $("open-error-dialog").close());
    $("startup-error-close").addEventListener("click", () => $("startup-error-dialog").close());
    void window.__TAURI__.event.listen("mypassword-open-stage", event => {
        if (typeof event.payload === "string") openStage = event.payload;
    });
    const chooseMigration = () => new Promise(resolve => {
        const dialog = $("migration-dialog");
        const errorBox = $("migration-error");
        const buttons = [$("migration-new"), $("migration-copy")];
        errorBox.hidden = true;
        dialog.oncancel = event => event.preventDefault();
        const choose = async migrate => {
            buttons.forEach(button => { button.disabled = true; });
            try {
                const settings = await TauriVaultStorage.initializeSettings(migrate);
                dialog.close();
                resolve(settings);
            } catch (error) {
                errorBox.textContent = migrate
                    ? `${TauriVaultStorage.describeError(error)} 旧配置未被修改。可选择创建全新设置。`
                    : `${TauriVaultStorage.describeError(error)} 无法在程序所在目录创建配置；请将软件移至可写目录。`;
                errorBox.hidden = false;
                buttons.forEach(button => { button.disabled = false; });
            }
        };
        $("migration-copy").onclick = () => void choose(true);
        $("migration-new").onclick = () => void choose(false);
        dialog.showModal();
    });
    void (async () => {
        let startupError = null;
        let windowShown = false;
        try {
            const status = await TauriVaultStorage.bootstrapStatus();
            if (status === "portable") {
                configuredSettings = await TauriVaultStorage.settings();
            } else if (status === "legacy") {
                showHome();
                await window.__TAURI__.window.getCurrentWindow().show();
                windowShown = true;
                configuredSettings = await chooseMigration();
            } else if (status === "new") {
                configuredSettings = await TauriVaultStorage.initializeSettings(false);
            } else { throw new Error("未知配置初始化状态。"); }
        } catch (error) {
            startupError = error;
        }
        showHome();
        try { if (!windowShown) await window.__TAURI__.window.getCurrentWindow().show(); }
        catch (error) { window.alert(`无法显示应用窗口：${error.message || "未知错误"}`); return; }
        if (startupError) {
            $("startup-error-message").textContent = `${TauriVaultStorage.describeError(startupError)} 原配置未被自动覆盖，请检查程序目录或在 Settings 中明确修改。`;
            $("startup-error-dialog").showModal();
        }
        if (!startupError && !configuredSettings?.mode) openSettings();
    })();
}

async function openVault() {
    if (busy || editing || ["Locking", "UnmountPending", "UnmountFailed"].includes(lifecycleState)) return;
    if (root) { setStatus("请先锁定当前密码库。"); return; }
    busy = true;
    if (desktop) $("home-open").disabled = true;
    openStage = desktop && configuredSettings?.mode === "managed" ? "VC_LAUNCH" : "VAULT_ROOT_AUTH";
    lifecycleState = desktop && configuredSettings?.mode === "managed" ? "Mounting" : "Verifying";
    setStatus(lifecycleState === "Mounting" ? "正在挂载密码库…" : "正在验证密码库…");
    try {
        const chosen = await VaultStorage.open();
        if (!chosen) {
            if (desktop && configuredSettings?.mode === "managed") throw TauriVaultStorage.stageError(new Error("打开操作没有返回授权结果。"), "VAULT_ROOT_AUTH", "OPEN_EMPTY");
            lifecycleState = "Locked"; setStatus("操作已取消。"); return;
        }
        lifecycleState = "Verifying";
        root = chosen;
        expandedCards.clear();
        $("search").value = "";
        setEnabled(false);
        await loadLayout();
        openStage = "VAULT_SCAN";
        try { await refresh(); }
        catch (error) { throw desktop ? TauriVaultStorage.stageError(error, "VAULT_SCAN", "SCAN_FAILED") : error; }
        openStage = "VAULT_LOAD_COMPLETE";
        vaultLoaded = true;
        showPath(chosen.displayPath);
        showVault();
        setEnabled(true);
        lifecycleState = "Unlocked";
    } catch (error) {
        if (desktop && !error.stage) error = TauriVaultStorage.stageError(error, openStage || "VAULT_ROOT_AUTH", "OPEN_FAILED");
        vaultLoaded = false;
        if (root) {
            const failed = root;
            root = null;
            records = [];
            expandedCards.clear();
            layoutOrder = [];
            layoutSource = null;
            setEnabled(false);
            render();
            try { await failed.close(); }
            catch (closeError) { error = TauriVaultStorage.attachCleanupError(error, closeError); }
        }
        clearPath();
        showHome();
        try {
            if (desktop && await hasUnmountPending()) {
                showUnmountFailure(error);
                return;
            }
            lifecycleState = desktop && configuredSettings?.mode === "managed" ? "MountFailed" : "Locked";
            if (error.name !== "AbortError") {
                if (desktop) {
                    $("open-error-message").textContent = TauriVaultStorage.describeError(error);
                    $("open-error-dialog").showModal();
                } else errorStatus(error);
            }
        } catch {
            lifecycleState = "MountFailed";
            if (desktop) {
                $("open-error-message").textContent = "无法核实应用的卸载状态。请在 VeraCrypt 检查挂载列表；应用不会猜测卷的归属或自动卸载。";
                $("open-error-dialog").showModal();
            }
        }
    } finally { busy = false; if (desktop) $("home-open").disabled = ["UnmountPending", "UnmountFailed"].includes(lifecycleState); }
}
$("open").addEventListener("click", () => void openVault());
$("home-open").addEventListener("click", () => void openVault());
$("search").addEventListener("input", render);
$("category").addEventListener("change", () => { if (!editing) render(); });

$("add-record").addEventListener("click", async () => {
    if (!root || busy || editing || lifecycleState === "Locking") return;
    busy = true;
    let id = null;
    try {
        const category = $("category").value || "uncategorized";
        id = `record-${Date.now().toString(36)}-${crypto.randomUUID().slice(0, 8)}`;
        const fields = ["url", "username", "password"].map(key => ({
            id: `f_${crypto.randomUUID().replace(/-/g, "")}`, key, label: KEY_PRESETS[key], value: "", secret: key === "password"
        }));
        const content = VaultData.create({ id, title: "新记录", category, fields, body: "\n## 备注\n\n## 附件\n" });
        const filename = `${id}.md`;
        await root.createRecord([...category.split("/"), filename], content);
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
    if (!root || busy || editing || lifecycleState === "Locking") return;
    busy = true;
    try {
        const name = `records-${Date.now()}-${crypto.randomUUID().slice(0, 8)}.csv`;
        await root.writeExport(name, VaultData.exportCSV(records.map(item => ({ ...item.parsed, path: item.path }))));
        setStatus(`已导出到加密目录 Exports/${name}（包含明文敏感字段）。`);
    } catch (error) { errorStatus(error); }
    finally { busy = false; }
});

$("import").addEventListener("click", async () => {
    if (!root || busy || editing || lifecycleState === "Locking") return;
    busy = true;
    try {
        const text = await root.pickCsv();
        if (text === null) return;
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
            const filename = `${group.id}.md`;
            try { await root.createRecord([...group.category.split("/"), filename], content); }
            catch (error) {
                if (error.name === "AlreadyExistsError") { skipped++; continue; }
                throw error;
            }
            known.add(group.id);
            imported++;
        }
        await refresh();
        setStatus(`${format === "google" ? "Google" : "密码库"} CSV 导入完成：新增 ${imported} 条，跳过 ${skipped} 条；文件均写入所选目录。${format === "google" ? "原始导出 CSV 请自行安全删除。" : ""}`);
    } catch (error) { if (error.name !== "AbortError") errorStatus(error); }
    finally { busy = false; }
});

async function lockVault() {
    if (lifecycleState === "Locking") return false;
    if (desktop && !root) {
        try {
            if (await hasUnmountPending()) {
                showUnmountFailure(new Error("应用挂载的卷仍未卸载。"));
                return false;
            }
        } catch {
            window.alert("无法核实应用的卸载状态，请在 VeraCrypt 检查挂载列表。");
            return false;
        }
    }
    if (busy && ["Mounting", "Verifying"].includes(lifecycleState)) {
        setStatus("请先完成或取消当前挂载与授权操作。");
        return false;
    }
    if (editing && !confirm("当前编辑未保存，确定锁定并丢弃编辑内容吗？")) return false;
    lifecycleState = "Locking";
    setStatus("正在等待写入完成并锁定…");
    while (busy) await new Promise(resolve => setTimeout(resolve, 30));
    if (cancelCardDrag) await cancelCardDrag();
    busy = true;
    const previous = root;
    let closedManually = false;
    if (desktop && configuredSettings?.mode === "manual" && previous) {
        try {
            await previous.close();
            closedManually = true;
        } catch (error) {
            lifecycleState = "Unlocked";
            busy = false;
            window.alert(`无法撤销密码库访问授权：${error.message || "未知错误"}`);
            return false;
        }
    }
    root = null;
    vaultLoaded = false;
    clearPath();
    records = [];
    expandedCards.clear();
    categoryFolders.clear();
    layoutOrder = [];
    layoutSource = null;
    layoutWarning = "";
    editing = false;
    for (const dialog of document.querySelectorAll("dialog[open]")) dialog.close();
    for (const dialog of [$("field-dialog"), $("details")]) {
        dialog.oncancel = null;
        for (const element of dialog.querySelectorAll("*")) {
            element.onclick = null;
            element.onsubmit = null;
            element.onchange = null;
            if (element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement) {
                if (element.type === "checkbox") element.checked = false;
                else element.value = "";
            }
        }
    }
    $("detail-category").replaceChildren();
    for (const id of ["field-error", "detail-error"]) $(id).textContent = "";
    $("search").value = "";
    $("category").replaceChildren(new Option("全部分类", ""));
    setEnabled(false);
    render();
    if (desktop) showHome();
    try {
        if (desktop && previous && !closedManually) lifecycleState = "UnmountPending";
        if (previous && !closedManually) await previous.close();
        lifecycleState = "Locked";
        setStatus(desktop ? "已锁定。" : "页面已清空。请按现有流程关闭窗口并卸载加密卷。");
        return true;
    } catch (error) {
        try {
            if (desktop && await hasUnmountPending()) showUnmountFailure(error);
            else {
                lifecycleState = "Locked";
                desktop ? window.alert(error.message || "锁定失败。") : errorStatus(error);
            }
        } catch {
            lifecycleState = "Error";
            window.alert("无法核实应用的卸载状态，请在 VeraCrypt 检查挂载列表。");
        }
        return false;
    } finally { busy = false; }
}
async function exitAfterLock() {
    if (!await lockVault()) return;
    if (!desktop) return;
    try { await window.__TAURI__.window.getCurrentWindow().close(); }
    catch (error) {
        showHome();
        window.alert(`密码库已锁定，但窗口未能关闭：${error.message || "未知错误"}`);
    }
}
async function retryUnmount() {
    if (lifecycleState !== "UnmountFailed") return;
    $("retry-unmount").disabled = true;
    $("pending-retry").disabled = true;
    lifecycleState = "UnmountPending";
    try {
        await TauriVaultStorage.retryUnmount();
        lifecycleState = "Locked";
        $("lock-error-dialog").close();
        $("pending-unmount").hidden = true;
        $("home-open").disabled = false;
        $("settings-open").disabled = false;
        try { await window.__TAURI__.window.getCurrentWindow().close(); }
        catch (error) { showHome(); window.alert(`加密卷已卸载，但窗口未能关闭：${error.message || "未知错误"}`); }
    } catch (error) { showUnmountFailure(error); }
    finally { $("retry-unmount").disabled = false; $("pending-retry").disabled = false; }
}
$("retry-unmount").addEventListener("click", () => void retryUnmount());
$("pending-retry").addEventListener("click", () => void retryUnmount());
$("pending-options").addEventListener("click", () => $("lock-error-dialog").showModal());
$("lock-return").addEventListener("click", () => {
    $("lock-error-dialog").close();
    showPendingHome();
});
$("lock-close-anyway").addEventListener("click", async () => {
    $("lock-close-anyway").disabled = true;
    try {
        await TauriVaultStorage.abandonPending();
        $("lock-error-dialog").close();
        await window.__TAURI__.window.getCurrentWindow().close();
    } catch (error) {
        $("lock-error-message").textContent = TauriVaultStorage.describeError(error);
    } finally { $("lock-close-anyway").disabled = false; }
});
$("exit").addEventListener("click", () => void exitAfterLock());
if (desktop) window.__TAURI__.event.listen("mypassword-close-requested", async () => {
    if (lifecycleState !== "UnmountFailed") { await exitAfterLock(); return; }
    try {
        const status = await TauriVaultStorage.pendingStatus();
        if (status === "gone" || status === "none") {
            $("lock-error-dialog").close();
            await window.__TAURI__.window.getCurrentWindow().close();
        } else {
            $("lock-error-message").textContent = status === "mounted"
                ? "加密卷仍处于挂载状态。可重试卸载，或仍然关闭程序并自行检查 VeraCrypt。"
                : "无法核实加密卷状态。可重试核验，或仍然关闭程序并自行检查 VeraCrypt。";
            if (!$("lock-error-dialog").open) $("lock-error-dialog").showModal();
        }
    } catch (error) { showUnmountFailure(error); }
});
render();
