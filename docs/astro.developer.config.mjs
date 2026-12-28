import { defineConfig } from "astro/config";
import { unified } from "@astrojs/markdown-remark";
import starlight from "@astrojs/starlight";
import rehypeMermaid from "@beoe/rehype-mermaid";
import starlightCopyButton from "starlight-copy-button";
import starlightLinksValidator from "starlight-links-validator";
import starlightScrollToTop from "starlight-scroll-to-top";

const siteUrl = "https://yggdrasil.docs.astercosm.com";

function assertUniqueSidebarLinks(sidebar) {
	const seen = new Map();

	function visit(items, section) {
		for (const item of items ?? []) {
			if (!item.link || item.link.startsWith("http")) {
				visit(item.items, `${section} / ${item.label}`);
				continue;
			}

			const previous = seen.get(item.link);
			if (previous) {
				throw new Error(
					`Duplicate developer sidebar link: ${item.link} appears in both "${previous}" and "${section} / ${item.label}"`,
				);
			}

			seen.set(item.link, section);
			visit(item.items, `${section} / ${item.label}`);
		}
	}

	for (const group of sidebar) {
		visit(group.items, group.label);
	}

	return sidebar;
}

const sidebar = assertUniqueSidebarLinks([
	{
		label: "开始",
		translations: { "en-US": "Start" },
		collapsed: false,
		items: [
			{ label: "开发者指南", translations: { "en-US": "Developer Guide" }, link: "/" },
		],
	},
	{
		label: "架构",
		translations: { "en-US": "Architecture" },
		collapsed: false,
		items: [
			{ label: "架构总览", translations: { "en-US": "Architecture Overview" }, link: "/architecture/" },
			{ label: "服务模块所有权", translations: { "en-US": "Service Module Ownership" }, link: "/architecture/service-ownership/" },
			{ label: "配置模型", translations: { "en-US": "Configuration Model" }, link: "/architecture/config-model/" },
			{ label: "认证模型", translations: { "en-US": "Authentication Model" }, link: "/architecture/auth-model/" },
			{ label: "材质生命周期", translations: { "en-US": "Texture Lifecycle" }, link: "/architecture/texture-lifecycle/" },
			{ label: "材质搜索", translations: { "en-US": "Texture Search" }, link: "/architecture/texture-search/" },
			{ label: "缓存", translations: { "en-US": "Caching" }, link: "/architecture/caching/" },
			{ label: "日志", translations: { "en-US": "Logging" }, link: "/architecture/logging/" },
		],
	},
	{
		label: "实现说明",
		translations: { "en-US": "Implementation Guides" },
		collapsed: true,
		items: [
			{
				label: "管理 API 速查",
				translations: { "en-US": "Admin API Quick Reference" },
				link: "/api/",
			},
			{ label: "Yggdrasil API", translations: { "en-US": "Yggdrasil API" }, link: "/yggdrasil-api/" },
			{ label: "用户能力封禁", translations: { "en-US": "User Capability Bans" }, link: "/user-bans/" },
			{ label: "邮件运行时扩展", translations: { "en-US": "Mail Runtime Extension" }, link: "/mail-runtime/" },
			{ label: "GitHub 自动化", translations: { "en-US": "GitHub Automation" }, link: "/contributing/github-automation/" },
		],
	},
	{
		label: "工作记录",
		translations: { "en-US": "Records" },
		collapsed: true,
		items: [
			{
				label: "文档站 IA 重构迁移地图",
				translations: { "en-US": "Docs IA Migration Map" },
				link: "/records/docs-ia-migration-map/",
			},
		],
	},
	{
		label: "开发维护",
		translations: { "en-US": "Development and Maintenance" },
		collapsed: true,
		items: [
			{ label: "渲染基准", translations: { "en-US": "Render Benchmarks" }, link: "/render-benchmarks/" },
		],
	},
]);

export default defineConfig({
	site: siteUrl,
	base: "/developer",
	srcDir: "./src-developer",
	publicDir: "./src-developer/public",
	outDir: "./dist-developer",
	build: { format: "directory" },
	trailingSlash: "always",
	markdown: {
		processor: unified({
			rehypePlugins: [
				[
					rehypeMermaid,
					{
						strategy: "inline",
						darkScheme: "class",
						mermaidConfig: {
							theme: "default",
							themeVariables: {
								fontFamily: "ui-sans-serif, system-ui, sans-serif",
								fontSize: "14px",
								primaryColor: "#f0fdfa",
								primaryTextColor: "#134e4a",
								primaryBorderColor: "#5eead4",
								lineColor: "#0f766e",
								secondaryColor: "#ccfbf1",
								tertiaryColor: "#edf5f3",
							},
							flowchart: {
								htmlLabels: true,
								nodeSpacing: 28,
								rankSpacing: 34,
								padding: 10,
							},
						},
					},
				],
			],
		}),
	},
	integrations: [
		starlight({
			title: "AsterYggdrasil Developer Docs",
			description: "AsterYggdrasil 源码架构、服务边界和开发约定。",
			disable404Route: true,
			defaultLocale: "root",
			locales: {
				root: { label: "简体中文", lang: "zh-CN" },
				en: { label: "English", lang: "en-US" },
			},
			favicon: "/favicon.svg",
			lastUpdated: true,
			credits: false,
			social: [
				{
					icon: "github",
					label: "GitHub",
					href: "https://github.com/AsterCommunity/AsterYggdrasil",
				},
			],
			sidebar,
			editLink: {
				baseUrl: "https://github.com/AsterCommunity/AsterYggdrasil/edit/master/developer-docs/",
			},
			customCss: ["./src/styles/site.css"],
			components: {
				Head: "./src/components/Head.astro",
				Header: "./src/components/Header.astro",
				PageFrame: "./src/components/PageFrame.astro",
			},
			head: [
				{
					tag: "meta",
					attrs: { name: "theme-color", content: "#0f766e" },
				},
			],
			plugins: [
				starlightCopyButton({
					label: "复制本页 / Copy page",
					successLabel: "已复制 / Copied",
					errorLabel: "复制失败 / Copy failed",
					stateDuration: 1800,
					iconOnly: true,
				}),
				starlightLinksValidator({ errorOnRelativeLinks: true }),
				starlightScrollToTop({
					position: "right",
					tooltipText: { "zh-CN": "返回顶部", en: "Scroll to top" },
					smoothScroll: true,
					threshold: 300,
					borderRadius: "50",
					showProgressRing: true,
					progressRingColor: "var(--sl-color-accent)",
					showOnHomepage: true,
				}),
			],
		}),
	],
});
