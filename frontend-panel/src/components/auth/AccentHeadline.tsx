export function AccentHeadline({ text }: { text: string }) {
	const [before, after] = text.split("Aster");
	if (after === undefined) return text;
	return (
		<>
			{before}
			<span className="text-primary">Aster</span>
			{after}
		</>
	);
}
