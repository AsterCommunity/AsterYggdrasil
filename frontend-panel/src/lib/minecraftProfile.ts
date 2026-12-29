/**
 * Short display form of a Minecraft profile UUID for cards and headers;
 * the copy action always copies the full id.
 */
export function shortMinecraftProfileUuid(id: string) {
	return id.length > 16 ? `${id.slice(0, 8)}…${id.slice(-4)}` : id;
}
