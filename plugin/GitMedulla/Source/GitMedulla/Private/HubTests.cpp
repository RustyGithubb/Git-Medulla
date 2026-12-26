#include "HubCli.h"
#include "Misc/AutomationTest.h"
#include "ToolMenus.h"

#if WITH_DEV_AUTOMATION_TESTS

/** Lancer : UnrealEditor Projet.uproject -ExecCmds="Automation RunTests Hub; Quit" */
IMPLEMENT_SIMPLE_AUTOMATION_TEST(FHubMenusTest, "Hub.Menus", EAutomationTestFlags::EditorContext | EAutomationTestFlags::ProductFilter)

bool FHubMenusTest::RunTest(const FString&)
{
	UToolMenus* All = UToolMenus::Get();
	UToolMenu* Main = All->ExtendMenu("LevelEditor.MainMenu");
	TestNotNull(TEXT("menu Git Medulla"), Main->FindSection("Hub"));
	UToolMenu* Bar = All->ExtendMenu("LevelEditor.StatusBar.ToolBar");
	TestNotNull(TEXT("état du projet"), Bar->FindSection("Hub"));
	UToolMenu* Asset = All->ExtendMenu("ContentBrowser.AssetContextMenu");
	TestNotNull(TEXT("clic droit sur un asset"), Asset->FindSection("Hub"));
	return true;
}

IMPLEMENT_SIMPLE_AUTOMATION_TEST(FHubStatusTest, "Hub.Etat", EAutomationTestFlags::EditorContext | EAutomationTestFlags::ProductFilter)

bool FHubStatusTest::RunTest(const FString&)
{
	struct FState
	{
		bool bDone = false;
		FHubAnswer Status;
		FHubAnswer Refused;
	};
	const TSharedRef<FState> State = MakeShared<FState>();
	HubCli::Run({ TEXT("status") }, [State](const FHubAnswer& Answer)
	{
		State->Status = Answer;
		// Accents et guillemets : le nom doit arriver intact.
		FHubDemand Demand{ TEXT("lock") };
		Demand.Files.Add(TEXT("/ailleurs/Forêt \"d'hiver\".uasset"));
		HubCli::Run(MoveTemp(Demand), [State](const FHubAnswer& Second)
		{
			State->Refused = Second;
			State->bDone = true;
		});
	});
	AddCommand(new FFunctionLatentCommand([this, State]
	{
		if (!State->bDone)
		{
			return false;
		}
		TestTrue(TEXT("état lu"), State->Status.bOk && State->Status.Data->HasField(TEXT("git")));
		TestFalse(TEXT("fichier d'ailleurs refusé"), State->Refused.bOk);
		TestTrue(TEXT("nom intact : ") + State->Refused.Error, State->Refused.Error.Contains(TEXT("Forêt \"d'hiver\".uasset")));
		return true;
	}));
	return true;
}

#endif
