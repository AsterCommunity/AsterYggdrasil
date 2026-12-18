import { copyFile, mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const docsRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const sourceRoot = resolve(docsRoot, "..", "developer-docs");
const generatedRoot = join(docsRoot, "src-developer");
const generatedContentRoot = join(generatedRoot, "content", "docs");
const generatedI18nRoot = join(generatedRoot, "content", "i18n");
const generatedPublicRoot = join(generatedRoot, "public");
const developerBase = "/developer";
const githubEditRoot = "https://github.com/AsterCommunity/AsterYggdrasil/edit/master/developer-docs";

await rm(generatedRoot, { recursive: true, force: true });
await mkdir(generatedContentRoot, { recursive: true });
await mkdir(generatedI18nRoot, { recursive: true });
await mkdir(generatedPublicRoot, { recursive: true });
await copyFile(join(docsRoot, "public", "favicon.svg"), join(generatedPublicRoot, "favicon.svg"));
await copyFile(
	join(docsRoot, "src", "content", "i18n", "zh-CN.json"),
	join(generatedI18nRoot, "zh-CN.json"),
);
await writeFile(
	join(generatedRoot, "content.config.ts"),
	[
		'import { defineCollection } from "astro:content"',
		'import { docsLoader, i18nLoader } from "@astrojs/starlight/loaders"',
		'import { docsSchema, i18nSchema } from "@astrojs/starlight/schema"',
		"",
		"export const collections = {",
		"\tdocs: defineCollection({ loader: docsLoader(), schema: docsSchema() }),",
		"\ti18n: defineCollection({ loader: i18nLoader(), schema: i18nSchema() }),",
		"}",
		"",
	].join("\n"),
	"utf8",
);

for (const language of [
	{ source: "zh-CN", destination: "" },
	{ source: "en", destination: "en" },
]) {
	await copyDirectory(
		join(sourceRoot, language.source),
		join(generatedContentRoot, language.destination),
	);
}

async function copyDirectory(sourceDirectory, destinationDirectory) {
	await mkdir(destinationDirectory, { recursive: true });
	const entries = await readdir(sourceDirectory, { withFileTypes: true });

	for (const entry of entries) {
		if (!entry.isFile() || !entry.name.endsWith(".md")) continue;

		const sourcePath = join(sourceDirectory, entry.name);
		const sourceRelativePath = relative(sourceRoot, sourcePath);
		const destinationName = entry.name === "README.md" ? "index.md" : entry.name;
		const destinationPath = join(destinationDirectory, destinationName);
		const content = await readFile(sourcePath, "utf8");
		const title = extractTitle(content, sourcePath);
		const body = rewriteLinks(stripTitle(content), sourcePath);
		const editPath = sourceRelativePath.split(sep).join("/");
		const frontmatter = [
			"---",
			`title: ${JSON.stringify(title)}`,
			`editUrl: ${JSON.stringify(`${githubEditRoot}/${editPath}`)}`,
			"---",
			"",
		].join("\n");

		await writeFile(destinationPath, `${frontmatter}${body.trimStart()}\n`, "utf8");
	}

	for (const entry of entries) {
		if (!entry.isDirectory()) continue;
		await copyDirectory(join(sourceDirectory, entry.name), join(destinationDirectory, entry.name));
	}
}

function extractTitle(content, sourcePath) {
	const title = content.match(/^#\s+(.+)$/m)?.[1]?.trim();
	if (!title) throw new Error(`Developer doc has no H1 title: ${sourcePath}`);
	return title.replace(/[`*_]/g, "");
}

function stripTitle(content) {
	return content.replace(/^#\s+.+(?:\r?\n)+/, "");
}

function rewriteLinks(content, sourcePath) {
	return content.replace(/\]\(([^)]+)\)/g, (match, rawTarget) => {
		const target = rawTarget.trim();
		if (!target || /^(?:#|https?:|mailto:|\/)/i.test(target)) return match;

		const fragmentIndex = target.indexOf("#");
		const targetPath = fragmentIndex === -1 ? target : target.slice(0, fragmentIndex);
		if (!targetPath.endsWith(".md")) return match;

		const resolvedPath = resolve(dirname(sourcePath), targetPath);
		const developerRelativePath = relative(sourceRoot, resolvedPath);
		if (developerRelativePath === ".." || developerRelativePath.startsWith(`..${sep}`)) return match;

		const [targetLanguage, ...targetParts] = developerRelativePath.split(sep);
		if (targetLanguage !== "zh-CN" && targetLanguage !== "en") return match;

		const slug = targetParts
			.join("/")
			.replace(/\.md$/, "")
			.replace(/(?:^|\/)(?:README|index)$/, "");
		const localePrefix = targetLanguage === "en" ? "en/" : "";
		const fragment = fragmentIndex === -1 ? "" : target.slice(fragmentIndex);
		const href = `${developerBase}/${localePrefix}${slug ? `${slug}/` : ""}${fragment}`;

		return `](${href})`;
	});
}
