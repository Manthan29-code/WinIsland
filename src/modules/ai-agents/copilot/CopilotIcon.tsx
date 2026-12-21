/** GitHub Copilot visor/goggles glyph in Copilot's blue accent. */
export function CopilotIcon({ size }: { size: number }) {
	return (
		<svg width={size} height={size} viewBox="0 0 24 24" fill="none" aria-hidden>
			<path
				d="M12 4.5C7.6 4.5 4.2 7 3.2 10.6L2.2 14.1C1.9 15.1 2.4 16.2 3.4 16.6L6 17.6C7.5 18.2 9.7 18.5 12 18.5C14.3 18.5 16.5 18.2 18 17.6L20.6 16.6C21.6 16.2 22.1 15.1 21.8 14.1L20.8 10.6C19.8 7 16.4 4.5 12 4.5Z"
				stroke="currentColor"
				strokeWidth="1.9"
				strokeLinejoin="round"
			/>
			<rect x="6.2" y="10.2" width="4.6" height="4.4" rx="2.2" stroke="currentColor" strokeWidth="1.7" />
			<rect x="13.2" y="10.2" width="4.6" height="4.4" rx="2.2" stroke="currentColor" strokeWidth="1.7" />
		</svg>
	);
}
