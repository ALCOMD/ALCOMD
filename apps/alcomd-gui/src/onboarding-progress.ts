import { invoke, isTauri } from "@tauri-apps/api/core";
import type { ExtensionInstallConsent } from "@alcomd/sdk";

export type OnboardingPurpose = "general" | "vrchat";
export type OnboardingStep = "appearance" | "purpose" | "vrchatResources" | "import" | "unityHub" | "directories";

export interface PendingOnboardingInstall extends ExtensionInstallConsent {
    planId: string;
    operationId: string | null;
}

export interface OnboardingProgress {
    completed: Exclude<OnboardingStep, "purpose">[];
    purpose: OnboardingPurpose | null;
    pendingInstall: PendingOnboardingInstall | null;
}

export interface OnboardingStore {
    read(): Promise<OnboardingProgress>;
    save(progress: OnboardingProgress): Promise<void>;
}

export const nativeOnboardingStore: OnboardingStore | undefined = isTauri() ? {
    read: () => invoke("gui_onboarding_get"),
    save: (progress) => invoke("gui_onboarding_save", { progress })
} : undefined;

export function createOnboardingPreview(): OnboardingStore {
    let progress: OnboardingProgress = { completed: [], purpose: null, pendingInstall: null };
    return {
        read: async () => progress,
        save: async (next) => { progress = next; }
    };
}

export function onboardingSteps(purpose: OnboardingPurpose | null): OnboardingStep[] {
    const steps: OnboardingStep[] = ["appearance", "purpose"];
    if (purpose === null) return steps;
    if (purpose === "vrchat") steps.push("vrchatResources");
    steps.push("import", "unityHub", "directories");
    return steps;
}

export function unfinishedOnboardingStep(progress: OnboardingProgress): OnboardingStep | undefined {
    return onboardingSteps(progress.purpose).find((step) => step === "purpose"
        ? progress.purpose === null
        : !progress.completed.includes(step));
}
