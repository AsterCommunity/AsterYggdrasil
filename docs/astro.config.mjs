import { defineConfig } from "astro/config";
import { unified } from "@astrojs/markdown-remark";
import starlight from "@astrojs/starlight";
import rehypeMermaid from "@beoe/rehype-mermaid";
import starlightCopyButton from "starlight-copy-button";
import starlightLinksValidator from "starlight-links-validator";
import starlightLlmsTxt from "starlight-llms-txt";
import starlightScrollToTop from "starlight-scroll-to-top";

const chineseDescription =
	"AsterYggdrasil 官方文档中心，覆盖 Minecraft 皮肤站、Yggdrasil/authlib-injector 接入、玩家身份、材质管理、管理员配置和部署维护。";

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
		translations: { en: "Start" },
		collapsed: false,
		items: [
			{ label: "开始总览", translations: { en: "Start Here" }, link: "/start/" },
			{ label: "快速开始", translations: { en: "Quick Start" }, link: "/start/quick-start/" },
			{
				label: "部署方式选择",
				translations: { en: "Choose a Deployment" },
				link: "/start/choose-deployment/",
			},
			{
				label: "常用流程",
				translations: { en: "Common Workflows" },
				link: "/start/common-workflows/",
			},
			{
				label: "首次启动与第一个管理员",
				translations: { en: "First Start and the First Admin" },
				link: "/start/first-admin/",
			},
		],
	},
	{
		label: "玩家",
		translations: { en: "Players" },
		collapsed: true,
		items: [
			{ label: "玩家使用", translations: { en: "Player Usage" }, link: "/players/" },
			{ label: "玩家身份", translations: { en: "Player Identities" }, link: "/players/profiles/" },
			{
				label: "材质与衣柜",
				translations: { en: "Textures and Wardrobe" },
				link: "/players/textures/",
			},
		],
	},
	{
		label: "接入",
		translations: { en: "Integration" },
		collapsed: true,
		items: [
			{
				label: "接入总览",
				translations: { en: "Integration Overview" },
				link: "/integration/",
			},
			{
				label: "启动器填写",
				translations: { en: "Launcher Setup" },
				link: "/integration/launcher-setup/",
			},
			{
				label: "启动器登录",
				translations: { en: "Launcher Login" },
				link: "/integration/launcher-login/",
			},
			{ label: "Yggdrasil API", link: "/integration/yggdrasil-api/" },
			{
				label: "Yggdrasil 转发",
				translations: { en: "Yggdrasil Forwarding" },
				link: "/integration/yggdrasil-forwarding/",
			},
			{
				label: "故障排查",
				translations: { en: "Troubleshooting" },
				link: "/integration/troubleshooting/",
			},
		],
	},
	{
		label: "管理",
		translations: { en: "Administration" },
		collapsed: true,
		items: [
			{
				label: "管理后台",
				translations: { en: "Admin Console" },
				link: "/admin/",
			},
			{
				label: "外部登录提供方",
				translations: { en: "External Auth Providers" },
				link: "/admin/external-auth/",
			},
			{
				label: "公共材质库管理",
				translations: { en: "Texture Library Administration" },
				link: "/admin/texture-library/",
			},
			{ label: "能力封禁", translations: { en: "Capability Bans" }, link: "/admin/user-bans/" },
			{
				label: "审计与后台任务",
				translations: { en: "Audit and Tasks" },
				link: "/admin/audit-tasks/",
			},
			{
				label: "对象存储",
				translations: { en: "Object Storage" },
				link: "/admin/object-storage/",
			},
			{
				label: "自定义前端",
				translations: { en: "Custom Frontend" },
				link: "/admin/custom-frontend/",
			},
		],
	},
	{
		label: "部署",
		translations: { en: "Deployment" },
		collapsed: true,
		items: [
			{
				label: "部署概览",
				translations: { en: "Deployment Overview" },
				link: "/deploy/",
			},
			{
				label: "单实例 Docker",
				translations: { en: "Single-Instance Docker" },
				link: "/deploy/docker/",
			},
			{
				label: "单实例 systemd",
				translations: { en: "Single-Instance systemd" },
				link: "/deploy/systemd/",
			},
			{
				label: "Kubernetes 部署",
				translations: { en: "Kubernetes Deployment" },
				link: "/deploy/kubernetes/",
			},
			{
				label: "反向代理",
				translations: { en: "Reverse Proxy" },
				link: "/deploy/reverse-proxy/",
			},
			{
				label: "前端部署到 CDN",
				translations: { en: "Frontend on a CDN" },
				link: "/deploy/frontend-cdn/",
			},
			{
				label: "多实例与负载均衡",
				translations: { en: "Multi-Instance and Load Balancing" },
				link: "/deploy/multi-instance/",
			},
			{
				label: "API / worker 分离",
				translations: { en: "API / Worker Roles" },
				link: "/deploy/roles/",
			},
		],
	},
	{
		label: "运维",
		translations: { en: "Operations" },
		collapsed: true,
		items: [
			{
				label: "运维概览",
				translations: { en: "Operations Overview" },
				link: "/ops/",
			},
			{
				label: "首次启动检查",
				translations: { en: "First-Start Checklist" },
				link: "/ops/first-check/",
			},
			{
				label: "生产上线检查",
				translations: { en: "Production Launch Checklist" },
				link: "/ops/launch-checklist/",
			},
			{ label: "监控", translations: { en: "Monitoring" }, link: "/ops/monitoring/" },
			{
				label: "备份与恢复",
				translations: { en: "Backup and Restore" },
				link: "/ops/backup/",
			},
			{
				label: "升级与版本迁移",
				translations: { en: "Upgrade and Version Migration" },
				link: "/ops/upgrade/",
			},
			{
				label: "故障排查",
				translations: { en: "Troubleshooting" },
				link: "/ops/troubleshooting/",
			},
			{ label: "运维 CLI", translations: { en: "Operations CLI" }, link: "/ops/cli/" },
		],
	},
	{
		label: "参考与项目",
		translations: { en: "Reference and Project" },
		collapsed: true,
		items: [
			{
				label: "参考总览",
				translations: { en: "Reference Overview" },
				link: "/reference/",
			},
			{
				label: "配置字段",
				translations: { en: "Configuration Fields" },
				collapsed: true,
				items: [
					{
						label: "配置总览",
						translations: { en: "Configuration Overview" },
						link: "/reference/config/",
					},
					{
						label: "部署形态与配置同步",
						translations: { en: "Deployment and Config Sync" },
						link: "/reference/config/deployment/",
					},
					{
						label: "服务器与进程",
						translations: { en: "Server and Processes" },
						link: "/reference/config/server/",
					},
					{
						label: "数据库",
						translations: { en: "Database" },
						link: "/reference/config/database/",
					},
					{
						label: "缓存",
						translations: { en: "Cache" },
						link: "/reference/config/cache/",
					},
					{
						label: "认证密钥与主密钥",
						translations: { en: "Auth Keys and Master Key" },
						link: "/reference/config/auth/",
					},
					{
						label: "对象存储",
						translations: { en: "Object Storage" },
						link: "/reference/config/object-storage/",
					},
					{
						label: "日志",
						translations: { en: "Logging" },
						link: "/reference/config/logging/",
					},
					{
						label: "可观测性",
						translations: { en: "Observability" },
						link: "/reference/config/observability/",
					},
					{
						label: "网络信任",
						translations: { en: "Network Trust" },
						link: "/reference/config/network-trust/",
					},
					{
						label: "访问限流",
						translations: { en: "Rate Limiting" },
						link: "/reference/config/rate-limit/",
					},
					{
						label: "自定义前端配置",
						translations: { en: "Frontend Config" },
						link: "/reference/config/frontend/",
					},
				],
			},
			{
				label: "系统设置",
				translations: { en: "System Settings" },
				collapsed: true,
				items: [
					{
						label: "运行时配置总览",
						translations: { en: "Runtime Overview" },
						link: "/reference/config/runtime/",
					},
					{
						label: "站点与跨域",
						translations: { en: "Site and CORS" },
						link: "/reference/config/runtime/site/",
					},
					{
						label: "Yggdrasil 协议",
						translations: { en: "Yggdrasil Protocol" },
						link: "/reference/config/runtime/yggdrasil/",
					},
					{
						label: "认证与会话",
						translations: { en: "Auth and Sessions" },
						link: "/reference/config/runtime/auth/",
					},
					{
						label: "审计",
						translations: { en: "Audit" },
						link: "/reference/config/runtime/audit/",
					},
					{
						label: "邮件",
						translations: { en: "Mail" },
						link: "/reference/config/runtime/mail/",
					},
					{
						label: "材质库与预览",
						translations: { en: "Library and Preview" },
						link: "/reference/config/runtime/texture-library/",
					},
					{
						label: "后台任务与维护",
						translations: { en: "Tasks and Maintenance" },
						link: "/reference/config/runtime/operations/",
					},
				],
			},
			{
				label: "材质处理机制",
				translations: { en: "Texture Processing" },
				link: "/reference/textures/",
			},
			{
				label: "运行架构",
				translations: { en: "Runtime Architecture" },
				link: "/reference/runtime-architecture/",
			},
			{ label: "常见问题速查", translations: { en: "FAQ" }, link: "/reference/faq/" },
			{
				label: "术语表",
				translations: { en: "Glossary" },
				link: "/reference/glossary/",
			},
			{
				label: "错误码处理",
				translations: { en: "Error Codes" },
				link: "/reference/errors/",
			},
			{
				label: "关于 AsterYggdrasil",
				translations: { en: "About AsterYggdrasil" },
				link: "/reference/about/",
			},
			{
				label: "文档贡献说明",
				translations: { en: "Contributing to the Docs" },
				link: "/reference/docs-contributing/",
			},
		],
	},
]);

const movedRoutes = {
	"/guide": "/",
	"/guide/about": "/reference/about",
	"/guide/audit-tasks": "/admin/audit-tasks",
	"/guide/configuration": "/reference/config",
	"/reference/configuration": "/reference/config",
	"/guide/custom-frontend": "/admin/custom-frontend",
	"/guide/docs-contributing": "/reference/docs-contributing",
	"/guide/faq": "/reference/faq",
	"/guide/getting-started": "/start/quick-start",
	"/guide/launcher-login": "/integration/launcher-login",
	"/guide/launcher-setup": "/integration/launcher-setup",
	"/guide/observability": "/reference/config/observability",
	"/guide/profiles": "/players/profiles",
	"/guide/storage": "/admin/object-storage",
	"/guide/troubleshooting": "/integration/troubleshooting",
	"/guide/user-bans": "/admin/user-bans",
	"/guide/user-guide": "/players",
	"/guide/yggdrasil-api": "/integration/yggdrasil-api",
	"/guide/yggdrasil-forwarding": "/integration/yggdrasil-forwarding",
	"/guide/yggdrasil-textures": "/players/textures",
	"/deployment": "/deploy",
	"/deployment/docker": "/deploy/docker",
	"/deployment/cli": "/ops/cli",
	"/deployment/upgrade-forge-beta1": "/ops/upgrade",
	"/deploy/cli": "/ops/cli",
	"/deploy/upgrade": "/ops/upgrade",
};

const redirects = Object.fromEntries(
	Object.entries(movedRoutes).flatMap(([from, to]) => [
		[from, to],
		[`/en${from}`, `/en${to}`],
	]),
);

export default defineConfig({
	site: "https://yggdrasil.docs.astercosm.com",
	trailingSlash: "always",
	build: { format: "directory" },
	redirects,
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
					lang: "en",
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
