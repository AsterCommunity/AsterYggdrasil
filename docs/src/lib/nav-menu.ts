export type NavLink = { label: string; href: string };
export type NavEntry = NavLink | { label: string; items: NavLink[] };

const chineseNavigation: NavEntry[] = [
	{ label: "首页", href: "/" },
	{
		label: "开始",
		items: [
			{ label: "快速开始", href: "/guide/getting-started/" },
			{ label: "用户手册", href: "/guide/user-guide/" },
			{ label: "常见问题", href: "/guide/faq/" },
		],
	},
	{
		label: "Minecraft",
		items: [
			{ label: "玩家档案", href: "/guide/profiles/" },
			{ label: "启动器填写", href: "/guide/launcher-setup/" },
			{ label: "启动器登录", href: "/guide/launcher-login/" },
			{ label: "Yggdrasil API", href: "/guide/yggdrasil-api/" },
			{ label: "Yggdrasil 转发", href: "/guide/yggdrasil-forwarding/" },
			{ label: "材质处理", href: "/guide/yggdrasil-textures/" },
		],
	},
	{
		label: "管理",
		items: [
			{ label: "管理员指南", href: "/guide/admin-guide/" },
			{ label: "配置和密钥", href: "/guide/configuration/" },
			{ label: "可观测性", href: "/guide/observability/" },
			{ label: "审计与后台任务", href: "/guide/audit-tasks/" },
			{ label: "能力封禁", href: "/guide/user-bans/" },
			{ label: "对象存储", href: "/guide/storage/" },
		],
	},
	{
		label: "部署",
		items: [
			{ label: "部署总览", href: "/deployment/" },
			{ label: "Docker 部署", href: "/deployment/docker/" },
			{ label: "运维 CLI", href: "/deployment/cli/" },
			{ label: "故障排查", href: "/guide/troubleshooting/" },
		],
	},
	{ label: "关于", href: "/guide/about/" },
	{ label: "开发者文档", href: "/developer/" },
];

const englishNavigation: NavEntry[] = [
	{ label: "Home", href: "/en/" },
	{
		label: "Get Started",
		items: [
			{ label: "Getting Started", href: "/en/guide/getting-started/" },
			{ label: "User Guide", href: "/en/guide/user-guide/" },
			{ label: "FAQ", href: "/en/guide/faq/" },
		],
	},
	{
		label: "Minecraft",
		items: [
			{ label: "Player Profiles", href: "/en/guide/profiles/" },
			{ label: "Launcher Setup", href: "/en/guide/launcher-setup/" },
			{ label: "Launcher Login", href: "/en/guide/launcher-login/" },
			{ label: "Yggdrasil API", href: "/en/guide/yggdrasil-api/" },
			{ label: "Yggdrasil Forwarding", href: "/en/guide/yggdrasil-forwarding/" },
			{ label: "Textures", href: "/en/guide/yggdrasil-textures/" },
		],
	},
	{
		label: "Admin",
		items: [
			{ label: "Admin Guide", href: "/en/guide/admin-guide/" },
			{ label: "Config and Keys", href: "/en/guide/configuration/" },
			{ label: "Observability", href: "/en/guide/observability/" },
			{ label: "Audit and Background Tasks", href: "/en/guide/audit-tasks/" },
			{ label: "User Capability Bans", href: "/en/guide/user-bans/" },
			{ label: "Object Storage", href: "/en/guide/storage/" },
		],
	},
	{
		label: "Deploy",
		items: [
			{ label: "Deployment Overview", href: "/en/deployment/" },
			{ label: "Docker Deployment", href: "/en/deployment/docker/" },
			{ label: "Operations CLI", href: "/en/deployment/cli/" },
			{ label: "Troubleshooting", href: "/en/guide/troubleshooting/" },
		],
	},
	{ label: "About", href: "/en/guide/about/" },
	{ label: "Developer Docs", href: "/developer/en/" },
];

export function getNavigation(locale: string | undefined): NavEntry[] {
	return locale === "en" ? englishNavigation : chineseNavigation;
}

function normalizePath(path: string): string {
	return path.length > 1 ? path.replace(/\/+$/, "") : path;
}

export function isCurrentPath(currentPath: string, href: string): boolean {
	const current = normalizePath(currentPath);
	const target = normalizePath(href);
	return current === target || (target !== "/" && target !== "/en/" && current.startsWith(`${target}/`));
}
