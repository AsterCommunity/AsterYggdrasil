/** A new password's strength as the password forms show it (0 to 4). */
export function getPasswordScore(password: string) {
	if (!password) return 0;
	let score = 0;
	if (password.length >= 8) score += 1;
	if (password.length >= 12) score += 1;
	if (/[a-z]/.test(password) && /[A-Z]/.test(password)) score += 1;
	if (/\d/.test(password)) score += 1;
	if (/[^A-Za-z0-9]/.test(password)) score += 1;
	return Math.min(score, 4);
}

/** The translation key naming a password score. */
export function passwordStrengthKey(score: number) {
	return score <= 1
		? "login.passwordStrengthWeak"
		: score <= 3
			? "login.passwordStrengthMedium"
			: "login.passwordStrengthStrong";
}
