import { describe, expect, it } from "vitest";
import enAccount from "@/i18n/locales/en-US/account.json";
import zhAccount from "@/i18n/locales/zh-CN/account.json";

describe("account copy regressions", () => {
	it("explains that wardrobe deletion unbinds identities without backend jargon", () => {
		expect(zhAccount.wardrobe.deleteDialogDescription).toContain("解除绑定");
		expect(zhAccount.wardrobe.deleteDialogDescription).not.toContain(
			"服务端规则清理",
		);
		expect(zhAccount.wardrobe.deleteDialogDescription).not.toContain(
			"材质文件",
		);

		expect(enAccount.wardrobe.deleteDialogDescription).toContain("unbound");
		expect(enAccount.wardrobe.deleteDialogDescription).not.toContain(
			"server rules",
		);
	});
});
