import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
	createPasskeyCredential,
	getPasskeyCredential,
	isConditionalPasskeyLoginAvailable,
	isWebAuthnSupported,
	WebAuthnCancelledError,
	WebAuthnOptionsError,
	WebAuthnUnsupportedError,
} from "./webauthn";

function bytes(...values: number[]) {
	return Uint8Array.from(values).buffer;
}

class FakePublicKeyCredential {
	id = "credential-id";
	rawId = bytes(251, 255);
	response: unknown;
	type = "public-key";
	constructor(response: unknown) {
		this.response = response;
	}
	getClientExtensionResults() {
		return { credProps: { rk: true } };
	}
}

class FakeAttestationResponse {
	attestationObject = bytes(1, 2, 3);
	clientDataJSON = bytes(4, 5);
	getTransports = vi.fn(() => ["usb", "nfc"]);
}

class FakeAssertionResponse {
	authenticatorData = bytes(6, 7);
	clientDataJSON = bytes(8, 9);
	signature = bytes(10, 11);
	userHandle: ArrayBuffer | null = bytes(12, 13);
}

const originalCredentials = Object.getOwnPropertyDescriptor(
	navigator,
	"credentials",
);
const originalPublicKeyCredential = Object.getOwnPropertyDescriptor(
	window,
	"PublicKeyCredential",
);
const originalAttestation = Object.getOwnPropertyDescriptor(
	window,
	"AuthenticatorAttestationResponse",
);
const originalAssertion = Object.getOwnPropertyDescriptor(
	window,
	"AuthenticatorAssertionResponse",
);

function restoreDescriptor(
	target: object,
	key: string,
	descriptor: PropertyDescriptor | undefined,
) {
	if (descriptor) {
		Object.defineProperty(target, key, descriptor);
	} else {
		Reflect.deleteProperty(target, key);
	}
}

function installWebAuthn(options: {
	conditional?: (() => Promise<boolean>) | null;
}) {
	const create = vi.fn();
	const get = vi.fn();
	Object.defineProperty(navigator, "credentials", {
		configurable: true,
		value: { create, get },
	});
	const FakeCredential = class extends FakePublicKeyCredential {
		static isConditionalMediationAvailable = options.conditional ?? undefined;
	};
	vi.stubGlobal("PublicKeyCredential", FakeCredential);
	vi.stubGlobal("AuthenticatorAttestationResponse", FakeAttestationResponse);
	vi.stubGlobal("AuthenticatorAssertionResponse", FakeAssertionResponse);
	return { create, get, FakeCredential };
}

beforeEach(() => {
	installWebAuthn({ conditional: vi.fn(async () => true) });
});

afterEach(() => {
	vi.unstubAllGlobals();
	restoreDescriptor(navigator, "credentials", originalCredentials);
	restoreDescriptor(window, "PublicKeyCredential", originalPublicKeyCredential);
	restoreDescriptor(
		window,
		"AuthenticatorAttestationResponse",
		originalAttestation,
	);
	restoreDescriptor(
		window,
		"AuthenticatorAssertionResponse",
		originalAssertion,
	);
});

describe("webauthn", () => {
	it("reports support and conditional mediation availability", async () => {
		expect(isWebAuthnSupported()).toBe(true);
		await expect(isConditionalPasskeyLoginAvailable()).resolves.toBe(true);

		installWebAuthn({ conditional: null });
		await expect(isConditionalPasskeyLoginAvailable()).resolves.toBe(false);

		installWebAuthn({
			conditional: vi.fn(async () => {
				throw new Error("denied");
			}),
		});
		await expect(isConditionalPasskeyLoginAvailable()).rejects.toThrow(
			"denied",
		);

		Reflect.deleteProperty(window, "PublicKeyCredential");
		expect(isWebAuthnSupported()).toBe(false);
		await expect(isConditionalPasskeyLoginAvailable()).resolves.toBe(false);
	});

	it("creates and serializes a passkey credential, converting base64url options", async () => {
		const { create } = installWebAuthn({ conditional: null });
		create.mockResolvedValue(
			new (
				window.PublicKeyCredential as unknown as new (
					response: unknown,
				) => PublicKeyCredential
			)(new FakeAttestationResponse()),
		);

		const result = await createPasskeyCredential({
			publicKey: {
				challenge: "-_8",
				excludeCredentials: [{ id: "AQID", type: "public-key" }],
				user: { displayName: "Alex", id: "BAUG", name: "alex" },
			},
		});

		const call = create.mock.calls[0]?.[0] as {
			publicKey: PublicKeyCredentialCreationOptions;
		};
		expect(
			Array.from(new Uint8Array(call.publicKey.challenge as ArrayBuffer)),
		).toEqual([251, 255]);
		expect(
			Array.from(new Uint8Array(call.publicKey.user.id as ArrayBuffer)),
		).toEqual([4, 5, 6]);
		expect(
			Array.from(
				new Uint8Array(
					call.publicKey.excludeCredentials?.[0]?.id as ArrayBuffer,
				),
			),
		).toEqual([1, 2, 3]);
		expect(result).toEqual({
			id: "credential-id",
			rawId: "-_8",
			response: {
				attestationObject: "AQID",
				clientDataJSON: "BAU",
				transports: ["usb", "nfc"],
			},
			type: "public-key",
			clientExtensionResults: { credProps: { rk: true } },
		});
	});

	it("omits transports when the authenticator response cannot report them", async () => {
		const { create } = installWebAuthn({ conditional: null });
		const response = new FakeAttestationResponse();
		Object.defineProperty(response, "getTransports", { value: undefined });
		create.mockResolvedValue(
			new (
				window.PublicKeyCredential as unknown as new (
					response: unknown,
				) => PublicKeyCredential
			)(response),
		);
		const result = await createPasskeyCredential({
			publicKey: { challenge: "AQID", user: { id: "BAUG" } },
		});
		expect(result.response).toMatchObject({ transports: undefined });
	});

	it("validates registration options and maps unsupported/cancelled/invalid results", async () => {
		const { create } = installWebAuthn({ conditional: null });
		for (const options of [null, {}, { publicKey: null }]) {
			await expect(createPasskeyCredential(options)).rejects.toBeInstanceOf(
				WebAuthnOptionsError,
			);
		}

		create.mockResolvedValueOnce(null);
		await expect(
			createPasskeyCredential({ publicKey: { challenge: "AQID" } }),
		).rejects.toBeInstanceOf(WebAuthnCancelledError);

		create.mockResolvedValueOnce(
			new (
				window.PublicKeyCredential as unknown as new (
					response: unknown,
				) => PublicKeyCredential
			)(new FakeAssertionResponse()),
		);
		await expect(
			createPasskeyCredential({ publicKey: { challenge: "AQID" } }),
		).rejects.toThrow("Invalid registration response");
	});

	it("normalizes WebAuthn DOM errors and preserves unrelated errors", async () => {
		const { create } = installWebAuthn({ conditional: null });
		create.mockRejectedValueOnce(
			new DOMException("user denied", "NotAllowedError"),
		);
		await expect(
			createPasskeyCredential({ publicKey: { challenge: "AQID" } }),
		).rejects.toMatchObject({
			message: "user denied",
			name: "WebAuthnCancelledError",
		});

		const abort = new DOMException("aborted", "AbortError");
		create.mockRejectedValueOnce(abort);
		await expect(
			createPasskeyCredential({ publicKey: { challenge: "AQID" } }),
		).rejects.toBeInstanceOf(WebAuthnCancelledError);

		const security = new DOMException("bad origin", "SecurityError");
		create.mockRejectedValueOnce(security);
		await expect(
			createPasskeyCredential({ publicKey: { challenge: "AQID" } }),
		).rejects.toBe(security);

		const plain = new Error("boom");
		create.mockRejectedValueOnce(plain);
		await expect(
			createPasskeyCredential({ publicKey: { challenge: "AQID" } }),
		).rejects.toBe(plain);
	});

	it("rejects unsupported browsers as WebAuthnUnsupportedError", async () => {
		Reflect.deleteProperty(window, "PublicKeyCredential");
		await expect(
			createPasskeyCredential({ publicKey: { challenge: "AQID" } }),
		).rejects.toBeInstanceOf(WebAuthnUnsupportedError);
		await expect(
			getPasskeyCredential({ publicKey: { challenge: "AQID" } }),
		).rejects.toBeInstanceOf(WebAuthnUnsupportedError);
	});

	it("gets and serializes an assertion with mediation and signal options", async () => {
		const { get } = installWebAuthn({ conditional: null });
		get.mockResolvedValue(
			new (
				window.PublicKeyCredential as unknown as new (
					response: unknown,
				) => PublicKeyCredential
			)(new FakeAssertionResponse()),
		);
		const controller = new AbortController();
		const result = await getPasskeyCredential(
			{
				mediation: "conditional",
				publicKey: {
					allowCredentials: [{ id: "AQID", type: "public-key" }],
					challenge: "BAUG",
				},
			},
			"required",
			controller.signal,
		);

		const request = get.mock.calls[0]?.[0] as CredentialRequestOptions;
		expect(request.mediation).toBe("required");
		expect(request.signal).toBe(controller.signal);
		expect(
			Array.from(new Uint8Array(request.publicKey?.challenge as ArrayBuffer)),
		).toEqual([4, 5, 6]);
		expect(
			Array.from(
				new Uint8Array(
					request.publicKey?.allowCredentials?.[0]?.id as ArrayBuffer,
				),
			),
		).toEqual([1, 2, 3]);
		expect(result).toEqual({
			id: "credential-id",
			rawId: "-_8",
			response: {
				authenticatorData: "Bgc",
				clientDataJSON: "CAk",
				signature: "Cgs",
				userHandle: "DA0",
			},
			type: "public-key",
			clientExtensionResults: { credProps: { rk: true } },
		});
	});

	it("handles empty user handle and invalid assertion responses", async () => {
		const { get } = installWebAuthn({ conditional: null });
		const assertion = new FakeAssertionResponse();
		assertion.userHandle = null;
		get.mockResolvedValueOnce(
			new (
				window.PublicKeyCredential as unknown as new (
					response: unknown,
				) => PublicKeyCredential
			)(assertion),
		);
		const result = await getPasskeyCredential({
			publicKey: { challenge: "AQID" },
		});
		expect(result.response).toMatchObject({ userHandle: undefined });

		get.mockResolvedValueOnce(
			new (
				window.PublicKeyCredential as unknown as new (
					response: unknown,
				) => PublicKeyCredential
			)(new FakeAttestationResponse()),
		);
		await expect(
			getPasskeyCredential({ publicKey: { challenge: "AQID" } }),
		).rejects.toThrow("Invalid authentication response");

		get.mockResolvedValueOnce(null);
		await expect(
			getPasskeyCredential({ publicKey: { challenge: "AQID" } }),
		).rejects.toThrow(WebAuthnCancelledError);
	});

	it("keeps non-string challenge/user ids as-is and rejects malformed authentication options", async () => {
		const { get } = installWebAuthn({ conditional: null });
		get.mockResolvedValue(
			new (
				window.PublicKeyCredential as unknown as new (
					response: unknown,
				) => PublicKeyCredential
			)(new FakeAssertionResponse()),
		);
		const challenge = bytes(1);
		const credentialId = bytes(2);
		await getPasskeyCredential({
			publicKey: {
				allowCredentials: [{ id: credentialId }],
				challenge,
			},
		});
		const request = get.mock.calls[0]?.[0] as CredentialRequestOptions;
		expect(request.publicKey?.challenge).toBe(challenge);
		expect(request.publicKey?.allowCredentials?.[0]?.id).toBe(credentialId);

		await expect(
			getPasskeyCredential({ publicKey: [] }),
		).rejects.toBeInstanceOf(WebAuthnOptionsError);
	});
});
