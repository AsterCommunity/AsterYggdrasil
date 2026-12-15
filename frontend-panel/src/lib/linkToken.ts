/**
 * The secret a mailed link carries in its URL fragment (`#token=…`), as
 * Forge's account flows build the link: the fragment never reaches the
 * server's logs or a `Referer`. Empty when the link has none.
 */
export function readLinkToken(hash: string): string {
	return new URLSearchParams(hash.replace(/^#/, "")).get("token")?.trim() ?? "";
}
