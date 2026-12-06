import { defineConfig } from "astro/config";
import starlight from "@astrojs/starlight";
import starlightLinksValidator from "starlight-links-validator";

const chineseDescription =
	"AsterYggdrasil 官方文档中心，覆盖 Minecraft 皮肤站、Yggdrasil/authlib-injector 接入、玩家档案、材质管理、管理员配置和部署维护。";

export default defineConfig({
	site: "https://yggdrasil.astercosm.com",
	trailingSlash: "never",
	integrations: [
		starlight({
			title: "AsterYggdrasil",
			disable404Route: true,
			description: chineseDescription,
			plugins: [starlightLinksValidator({ errorOnRelativeLinks: false })],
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
			sidebar: [
				{
					label: "使用指南",
					translations: { "en-US": "Guides" },
					items: [{ autogenerate: { directory: "guide" } }],
				},
				{
					label: "部署",
					translations: { "en-US": "Deployment" },
					items: [{ autogenerate: { directory: "deployment" } }],
				},
			],
			customCss: ["/src/styles/site.css"],
			components: {
				Header: "./src/components/Header.astro",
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
