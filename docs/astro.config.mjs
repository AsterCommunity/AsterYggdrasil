import { defineConfig } from "astro/config";
import { unified } from "@astrojs/markdown-remark";
import starlight from "@astrojs/starlight";
import rehypeMermaid from "@beoe/rehype-mermaid";
import starlightCopyButton from "starlight-copy-button";
import starlightLinksValidator from "starlight-links-validator";
import starlightLlmsTxt from "starlight-llms-txt";
import starlightScrollToTop from "starlight-scroll-to-top";

const chineseDescription =
	"AsterYggdrasil 官方文档中心，覆盖 Minecraft 皮肤站、Yggdrasil/authlib-injector 接入、玩家档案、材质管理、管理员配置和部署维护。";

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
					`Duplicate sidebar link: ${item.link} appears in both "${previous}" and "${section} / ${item.label}"`,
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
			{ label: "首页", translations: { "en-US": "Overview" }, link: "/" },
			{ label: "使用指南总览", translations: { "en-US": "Guides Overview" }, link: "/guide/" },
			{ label: "快速开始", translations: { "en-US": "Getting Started" }, link: "/guide/getting-started/" },
		],
	},
	{
		label: "玩家使用",
		translations: { "en-US": "Player Usage" },
		collapsed: true,
		items: [
			{ label: "用户手册", translations: { "en-US": "User Guide" }, link: "/guide/user-guide/" },
			{ label: "玩家档案", translations: { "en-US": "Player Profiles" }, link: "/guide/profiles/" },
			{ label: "材质处理", translations: { "en-US": "Texture Handling" }, link: "/guide/yggdrasil-textures/" },
			{ label: "常见问题速查", translations: { "en-US": "FAQ" }, link: "/guide/faq/" },
		],
	},
	{
		label: "接入协议",
		translations: { "en-US": "Protocol Integration" },
		collapsed: true,
		items: [
			{ label: "启动器填写", translations: { "en-US": "Launcher Setup" }, link: "/guide/launcher-setup/" },
			{ label: "启动器登录", translations: { "en-US": "Launcher Login" }, link: "/guide/launcher-login/" },
			{ label: "Yggdrasil 转发", translations: { "en-US": "Yggdrasil Forwarding" }, link: "/guide/yggdrasil-forwarding/" },
			{ label: "Yggdrasil API", link: "/guide/yggdrasil-api/" },
			{ label: "故障排查", translations: { "en-US": "Troubleshooting" }, link: "/guide/troubleshooting/" },
		],
	},
	{
		label: "管理维护",
		translations: { "en-US": "Admin Maintenance" },
		collapsed: true,
		items: [
			{ label: "管理员指南", translations: { "en-US": "Admin Guide" }, link: "/guide/admin-guide/" },
			{ label: "能力封禁", translations: { "en-US": "Capability Bans" }, link: "/guide/user-bans/" },
			{ label: "配置和密钥", translations: { "en-US": "Config and Keys" }, link: "/guide/configuration/" },
			{ label: "可观测性", translations: { "en-US": "Observability" }, link: "/guide/observability/" },
			{ label: "对象存储", translations: { "en-US": "Object Storage" }, link: "/guide/storage/" },
			{ label: "自定义前端", translations: { "en-US": "Custom Frontend" }, link: "/guide/custom-frontend/" },
			{ label: "审计与后台任务", translations: { "en-US": "Audit and Tasks" }, link: "/guide/audit-tasks/" },
		],
	},
	{
		label: "部署",
		translations: { "en-US": "Deployment" },
		collapsed: true,
		items: [
			{ label: "部署总览", translations: { "en-US": "Deployment Overview" }, link: "/deployment/" },
			{ label: "Docker", link: "/deployment/docker/" },
			{ label: "运维 CLI", translations: { "en-US": "Operations CLI" }, link: "/deployment/cli/" },
			{
				label: "升级到 Forge beta.1",
				translations: { "en-US": "Upgrading to Forge beta.1" },
				link: "/deployment/upgrade-forge-beta1/",
			},
		],
	},
	{
		label: "项目参考",
		translations: { "en-US": "Project Reference" },
		collapsed: true,
		items: [
			{ label: "关于", translations: { "en-US": "About" }, link: "/guide/about/" },
			{ label: "文档贡献说明", translations: { "en-US": "Contributing to the Docs" }, link: "/guide/docs-contributing/" },
		],
	},
]);

export default defineConfig({
	site: "https://yggdrasil.docs.astercosm.com",
	trailingSlash: "always",
	build: { format: "directory" },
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
			title: "AsterYggdrasil",
			logo: {
				light: "./src/assets/asteryggdrasil-banner-light.svg",
				dark: "./src/assets/asteryggdrasil-banner.svg",
				alt: "AsterYggdrasil",
				replacesTitle: true,
			},
			disable404Route: true,
			description: chineseDescription,
			plugins: [
				starlightCopyButton({
					label: "复制本页 / Copy page",
					successLabel: "已复制 / Copied",
					errorLabel: "复制失败 / Copy failed",
					stateDuration: 1800,
					iconOnly: true,
				}),
				starlightLinksValidator({ errorOnRelativeLinks: true }),
				starlightLlmsTxt(),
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
			defaultLocale: "root",
			locales: {
				root: {
					label: "简体中文",
					lang: "zh-CN",
				},
				en: {
					label: "English",
					lang: "en-US",
				},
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
			editLink: {
				baseUrl: "https://github.com/AsterCommunity/AsterYggdrasil/edit/master/docs/",
			},
			sidebar,
			customCss: ["/src/styles/site.css"],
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
				{
					tag: "meta",
					attrs: { property: "og:site_name", content: "AsterYggdrasil" },
				},
			],
		}),
	],
});
