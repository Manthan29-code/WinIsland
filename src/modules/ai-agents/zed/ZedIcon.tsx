import type { ComponentProps } from "react";

/** Zed IDE mark. */
export function ZedIcon({ size = 14, ...rest }: ComponentProps<"svg"> & { size?: number }) {
	return (
		<svg width={size} height={size} viewBox="0 0 24 24" fill="none" aria-hidden="true" {...rest}>
			<path
				d="M4.5 5.5H19.5L8.5 18.5H19.5"
				stroke="currentColor"
				strokeWidth="2.4"
				strokeLinecap="round"
				strokeLinejoin="round"
			/>
		</svg>
	);
}
