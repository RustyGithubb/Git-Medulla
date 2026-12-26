#pragma once

#include "CoreMinimal.h"
#include "Dom/JsonObject.h"

/** Ce qu'il faut demander à hub-cli. */
struct FHubDemand
{
	FString Command;
	/** Options sans valeur venant de l'utilisateur, comme « --panel send ». */
	FString Options;
	FString Message;
	/** Chemins complets. */
	TArray<FString> Files;
};

struct FHubAnswer
{
	bool bOk = false;
	TSharedPtr<FJsonObject> Data;
	/** En cas d'échec : message à montrer, et panneau du Hub où continuer, s'il y en a un. */
	FString Error;
	FString Panel;
};

/** Le plugin ne touche jamais à Git ni au compte : tout passe par le petit programme du Hub. */
namespace HubCli
{
	/** Lance la demande en arrière-plan. `Done` est appelé sur le fil de l'éditeur. */
	void Run(FHubDemand Demand, TFunction<void(const FHubAnswer&)> Done);
}
