import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { gzipSync } from "node:zlib";

const DIST_DIR = path.resolve("dist");
/** Public base the app is built with (Vite `base`). */
const APP_BASE = "/app/";
const ASSET_PREFIX = "assets/";
const ROUTES_DIR = path.resolve("src/router");
const WARMUP_SOURCE = path.resolve("src/lib/pwaWarmupLoaders.ts");

const BUDGETS = {
	entryRawBytes: 20 * 1024,
	entryGzipBytes: 7 * 1024,
	loginRawBytes: 12 * 1024,
	loginGzipBytes: 5 * 1024,
	precacheEntries: 450,
	precacheRawBytes: 5 * 1024 * 1024,
};

// Mirrors STARTUP_FORBIDDEN_PRECACHE_GLOBS in vite.config.ts: heavy or
// admin-only chunks must never ride the startup graph, the login graph, or
// the service worker precache. The locale split keeps `admin-*` locale
// chunks out of precache too, so the /admin/i pattern covers them.
const PRECACHE_FORBIDDEN = [
	/admin/i,
	/MinecraftPreview/,
	/RechartsTrendPlot/,
	/TextureWardrobe/,
	/preview-data/,
	/pwaWarmup/,
];

// The entry graph must not statically pull in the deferred config, theme, or
// public-shell modules; login and public pages load them as route chunks.
const ENTRY_FORBIDDEN = [
	...PRECACHE_FORBIDDEN,
	/frontendConfigStore/i,
	/themeStore/i,
	/PublicEntryShell/i,
	/ErrorPage/i,
	/AppShell/i,
];

const LOGIN_FORBIDDEN = PRECACHE_FORBIDDEN;

function fail(message) {
	throw new Error(`[startup-audit] ${message}`);
}

function readDistFile(relativePath) {
	const filePath = path.join(DIST_DIR, relativePath);
	if (!existsSync(filePath)) fail(`missing dist file: ${relativePath}`);
	return readFileSync(filePath, "utf8");
}

function readSourceFile(filePath) {
	if (!existsSync(filePath)) fail(`missing source file: ${filePath}`);
	return readFileSync(filePath, "utf8");
}

function fileSize(relativePath) {
	return statSync(path.join(DIST_DIR, relativePath)).size;
}

function gzipSize(relativePath) {
	return gzipSync(readFileSync(path.join(DIST_DIR, relativePath))).length;
}

function formatBytes(bytes) {
	return `${(bytes / 1024).toFixed(2)} KiB`;
}

function assertBudget(label, actual, max) {
	if (actual > max) {
		fail(`${label} is ${formatBytes(actual)}, over budget ${formatBytes(max)}`);
	}
}

function warnBudget(label, actual, max, format = String) {
	if (actual > max) {
		console.warn(
			`[startup-audit] ${label} is ${format(actual)}, over budget ${format(
				max,
			)}`,
		);
	}
}

function extractEntryScript() {
	const html = readDistFile("index.html");
	const match = html.match(/<script[^>]+type="module"[^>]+src="([^"]+)"/);
	if (!match) fail("could not find module entry script in index.html");
	return normalizeAssetPath(match[1]);
}

function normalizeAssetPath(value, fromDir = "") {
	const withoutQuery = value.split("?")[0];
	const normalized = path.posix.normalize(
		withoutQuery.startsWith(APP_BASE)
			? withoutQuery.slice(APP_BASE.length)
			: withoutQuery.startsWith("/")
				? withoutQuery.slice(1)
				: path.posix.join(fromDir, withoutQuery),
	);
	if (normalized.startsWith("..")) {
		fail(`asset path escaped dist: ${value}`);
	}
	return normalized;
}

function extractStaticImports(relativePath) {
	const source = readDistFile(relativePath);
	const dir = path.posix.dirname(relativePath);
	const imports = new Set();
	const patterns = [
		// The minified output writes `import"./a.js"` and `import{x}from"./b.js"`
		// without whitespace after the keyword.
		/import\s*(?:[^"'()]+?\s*from\s*)?["']([^"']+)["']/g,
		/export\s*(?:[^"'()]+?\s*from\s*)?["']([^"']+)["']/g,
	];

	for (const pattern of patterns) {
		for (const match of source.matchAll(pattern)) {
			const specifier = match[1];
			if (!specifier.startsWith(".")) continue;
			imports.add(normalizeAssetPath(specifier, dir));
		}
	}

	return imports;
}

function collectStaticGraph(entryPath) {
	const seen = new Set();
	const queue = [entryPath];

	while (queue.length > 0) {
		const current = queue.shift();
		if (!current || seen.has(current)) continue;
		seen.add(current);

		for (const imported of extractStaticImports(current)) {
			if (!seen.has(imported)) queue.push(imported);
		}
	}

	return seen;
}

function findAsset(prefix) {
	const entryHtml = readDistFile("index.html");
	const entryNames = [
		...entryHtml.matchAll(/(?:src|href)="(?:\/app)?\/?(assets\/[^"]+)"/g),
	]
		.map((match) => match[1])
		.filter((name) => name.startsWith(`${ASSET_PREFIX}${prefix}`));
	if (entryNames.length > 0) return entryNames[0];

	const assetDir = path.join(DIST_DIR, ASSET_PREFIX);
	const candidates = [];
	for (const name of readdirSyncCompat(assetDir)) {
		if (name.startsWith(prefix) && name.endsWith(".js")) {
			candidates.push(`${ASSET_PREFIX}${name}`);
		}
	}
	if (candidates.length === 0)
		fail(`could not find asset with prefix: ${prefix}`);
	if (candidates.length > 1) {
		fail(
			`multiple assets found for prefix ${prefix}: ${candidates.join(", ")}`,
		);
	}
	return candidates[0];
}

function readdirSyncCompat(dir) {
	if (!existsSync(dir)) fail(`missing asset directory: ${dir}`);
	return readdirSync(dir);
}

function extractPrecacheEntries() {
	const sw = readDistFile("sw.js");
	const entries = [];
	for (const match of sw.matchAll(/(?:"url"|url)\s*:\s*"([^"]+)"/g)) {
		entries.push(normalizeAssetPath(match[1]));
	}
	if (entries.length === 0) fail("could not find precache entries in sw.js");
	return entries;
}

function collectPrecacheRequiredAssets() {
	const entries = ["index.html"];
	const assetDir = path.join(DIST_DIR, ASSET_PREFIX);
	const cacheableExtensions = new Set([".js", ".css", ".mjs", ".woff2"]);

	for (const name of readdirSyncCompat(assetDir)) {
		const entry = `${ASSET_PREFIX}${name}`;
		if (
			cacheableExtensions.has(path.extname(name)) &&
			!PRECACHE_FORBIDDEN.some((pattern) => pattern.test(entry))
		) {
			entries.push(entry);
		}
	}

	return entries;
}

function assertNoForbidden(label, entries, patterns) {
	const violations = [...entries].filter((entry) =>
		patterns.some((pattern) => pattern.test(entry)),
	);
	if (violations.length > 0) {
		fail(`${label} contains forbidden assets: ${violations.join(", ")}`);
	}
}

function auditPrecache() {
	const entries = new Set(extractPrecacheEntries());
	const requiredEntries = collectPrecacheRequiredAssets();
	const missing = requiredEntries.filter((entry) => !entries.has(entry));
	if (missing.length > 0) {
		fail(`service worker precache is missing assets: ${missing.join(", ")}`);
	}

	const entryList = [...entries];
	assertNoForbidden("service worker precache", entryList, PRECACHE_FORBIDDEN);

	const totalBytes = entryList.reduce((sum, entry) => sum + fileSize(entry), 0);
	warnBudget("precache entry count", entryList.length, BUDGETS.precacheEntries);
	warnBudget(
		"precache raw size",
		totalBytes,
		BUDGETS.precacheRawBytes,
		formatBytes,
	);

	return { entries: entryList, totalBytes };
}

function auditStartupGraphs() {
	const entry = extractEntryScript();
	const login = findAsset("LoginPage-");
	const entryGraph = collectStaticGraph(entry);
	const loginGraph = new Set([...entryGraph, ...collectStaticGraph(login)]);

	assertNoForbidden("startup graph", entryGraph, ENTRY_FORBIDDEN);
	assertNoForbidden("login graph", loginGraph, LOGIN_FORBIDDEN);

	assertBudget("entry chunk raw size", fileSize(entry), BUDGETS.entryRawBytes);
	assertBudget(
		"entry chunk gzip size",
		gzipSize(entry),
		BUDGETS.entryGzipBytes,
	);
	assertBudget("login chunk raw size", fileSize(login), BUDGETS.loginRawBytes);
	assertBudget(
		"login chunk gzip size",
		gzipSize(login),
		BUDGETS.loginGzipBytes,
	);

	return { entry, entryGraph, login, loginGraph };
}

function auditWordmarkPreloads() {
	const html = readDistFile("index.html");
	const expected = [
		'<link rel="preload" as="image" href="%ASTERYGGDRASIL_WORDMARK_DARK_URL%" media="(prefers-color-scheme: light)" />',
		'<link rel="preload" as="image" href="%ASTERYGGDRASIL_WORDMARK_LIGHT_URL%" media="(prefers-color-scheme: dark)" />',
	];
	const missing = expected.filter((tag) => !html.includes(tag));
	if (missing.length > 0) {
		fail(`index.html is missing wordmark preloads: ${missing.join(", ")}`);
	}
}

function collectRouteLazyPageImports() {
	const routeFiles = [];
	const visit = (dir) => {
		for (const name of readdirSyncCompat(dir)) {
			const entryPath = path.join(dir, name);
			if (statSync(entryPath).isDirectory()) {
				visit(entryPath);
			} else if (name.endsWith(".tsx") || name.endsWith(".ts")) {
				routeFiles.push(entryPath);
			}
		}
	};
	visit(ROUTES_DIR);

	const routeImports = new Set();
	for (const filePath of routeFiles) {
		const source = readSourceFile(filePath);
		for (const match of source.matchAll(/import\("@\/pages\/([^"]+)"\)/g)) {
			routeImports.add(match[1]);
		}
	}
	return routeImports;
}

function auditWarmupCoverage() {
	const routeImports = collectRouteLazyPageImports();
	const warmupImports = new Set();
	const warmupSource = readSourceFile(WARMUP_SOURCE);
	for (const match of warmupSource.matchAll(/import\("@\/pages\/([^"]+)"\)/g)) {
		warmupImports.add(match[1]);
	}

	const missing = [...routeImports].filter((page) => !warmupImports.has(page));
	if (missing.length > 0) {
		fail(`warmup is missing lazy route pages: ${missing.join(", ")}`);
	}

	return {
		routeCount: routeImports.size,
		warmupRouteCount: warmupImports.size,
	};
}

function main() {
	if (!existsSync(DIST_DIR))
		fail("dist directory does not exist; run build first");

	auditWordmarkPreloads();
	const precache = auditPrecache();
	const startup = auditStartupGraphs();
	const warmup = auditWarmupCoverage();

	console.log("[startup-audit] ok");
	console.log(
		`[startup-audit] precache: ${precache.entries.length} entries, ${formatBytes(
			precache.totalBytes,
		)}`,
	);
	console.log(
		`[startup-audit] entry: ${startup.entry} (${formatBytes(
			fileSize(startup.entry),
		)} raw, ${formatBytes(gzipSize(startup.entry))} gzip), static graph ${
			startup.entryGraph.size
		} files`,
	);
	console.log(
		`[startup-audit] login: ${startup.login} (${formatBytes(
			fileSize(startup.login),
		)} raw, ${formatBytes(gzipSize(startup.login))} gzip), graph ${
			startup.loginGraph.size
		} files`,
	);
	console.log(
		`[startup-audit] warmup coverage: ${warmup.routeCount}/${warmup.warmupRouteCount} route pages covered`,
	);
}

main();
