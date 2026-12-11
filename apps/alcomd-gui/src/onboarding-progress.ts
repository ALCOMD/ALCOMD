import { invoke, isTauri } from "@tauri-apps/api/core";
import type { ExtensionInstallConsent } from "@alcomd/sdk";

export type OnboardingPurpose = "general" | "vrchat";
export type OnboardingStep = "appearance" | "purpose" | "import" | "unityHub" | "directories" | "finish";

export interface PendingOnboardingInstall extends ExtensionInstallConsent {
    planId: string;
    operationId: string | null;
}

export interface OnboardingProgress {
    completed: (Exclude<OnboardingStep, "purpose"> | "vrchatResources")[];
    purpose: OnboardingPurpose | null;
    pendingInstall: PendingOnboardingInstall | null;
}

export interface OnboardingStore {
    read(): Promise<OnboardingProgress>;
    save(progress: OnboardingProgress): Promise<void>;
    reset(): Promise<OnboardingProgress>;
}

export const nativeOnboardingStore: OnboardingStore | undefined = isTauri() ? {
    read: () => invoke("gui_onboarding_get"),
    save: (progress) => invoke("gui_onboarding_save", { progress }),
    reset: () => invoke("gui_onboarding_reset")
} : undefined;

export const onboardingSteps = ["appearance", "purpose", "import", "unityHub", "directories"] as const;

export function unfinishedOnboardingStep(progress: OnboardingProgress): OnboardingStep | undefined {
    if (progress.completed.includes("finish")) return undefined;
    return onboardingSteps.find((step) => step === "purpose"
        ? progress.purpose === null || (progress.purpose === "vrchat" && !progress.completed.includes("vrchatResources"))
        : !progress.completed.includes(step)) ?? "finish";
}
