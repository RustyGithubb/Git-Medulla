#include "AssetRegistry/AssetData.h"
#include "Containers/Ticker.h"
#include "ContentBrowserMenuContexts.h"
#include "FileHelpers.h"
#include "Framework/Application/SlateApplication.h"
#include "Framework/Notifications/NotificationManager.h"
#include "HAL/FileManager.h"
#include "HubCli.h"
#include "HubText.h"
#include "Misc/PackageName.h"
#include "Misc/Paths.h"
#include "Modules/ModuleManager.h"
#include "Styling/AppStyle.h"
#include "ToolMenus.h"
#include "UObject/Package.h"
#include "Widgets/Input/SButton.h"
#include "Widgets/Input/SCheckBox.h"
#include "Widgets/Input/SMultiLineEditableTextBox.h"
#include "Widgets/Layout/SBorder.h"
#include "Widgets/Layout/SBox.h"
#include "Widgets/Notifications/SNotificationList.h"
#include "Widgets/SBoxPanel.h"
#include "Widgets/SWindow.h"
#include "Widgets/Text/STextBlock.h"

namespace
{
	const FName Owner = TEXT("GitMedulla");
	/** Lecture sur le disque, puis demande au serveur. */
	constexpr double LocalSeconds = 120;
	constexpr double ServerSeconds = 600;

	struct FBooked
	{
		FString Who;
		bool bMine = false;
	};
}

class FGitMedullaModule : public IModuleInterface
{
public:
	virtual void StartupModule() override
	{
		if (IsRunningCommandlet() || !FSlateApplication::IsInitialized())
		{
			return;
		}
		UToolMenus::RegisterStartupCallback(FSimpleMulticastDelegate::FDelegate::CreateRaw(this, &FGitMedullaModule::Menus));
		Ticker = FTSTicker::GetCoreTicker().AddTicker(FTickerDelegate::CreateRaw(this, &FGitMedullaModule::Tick), 5.0f);
	}

	virtual void ShutdownModule() override
	{
		FTSTicker::GetCoreTicker().RemoveTicker(Ticker);
		UToolMenus::UnRegisterStartupCallback(this);
		UToolMenus::UnregisterOwner(Owner);
		// Une réponse qui arrive après ne doit plus rien toucher.
		Alive.Reset();
	}

private:
	/** État connu du projet. */
	bool bKnown = false;
	bool bGit = false;
	bool bTeam = false;
	bool bOffline = false;
	int32 Changes = 0;
	int32 Behind = 0;
	int32 Mine = 0;
	/** Chemin complet de l'asset → réservation. */
	TMap<FString, FBooked> Booked;

	/** Ce qui est en cours ; vide : rien. */
	FText Doing;
	bool bReading = false;
	double LastLocal = -LocalSeconds;
	double LastServer = -ServerSeconds;
	FTSTicker::FDelegateHandle Ticker;
	TSharedPtr<bool> Alive = MakeShared<bool>(true);

	bool Free() const { return Doing.IsEmpty(); }

	void Ask(FHubDemand Demand, TFunction<void(const FHubAnswer&)> Done)
	{
		HubCli::Run(MoveTemp(Demand), [Weak = TWeakPtr<bool>(Alive), Done = MoveTemp(Done)](const FHubAnswer& Answer)
		{
			if (Weak.IsValid())
			{
				Done(Answer);
			}
		});
	}

	bool Tick(float)
	{
		const double Now = FPlatformTime::Seconds();
		if (Now - LastLocal >= LocalSeconds)
		{
			Refresh(Now - LastServer >= ServerSeconds);
		}
		return true;
	}

	void Refresh(bool bServer)
	{
		if (bReading || !Free())
		{
			return;
		}
		bReading = true;
		LastLocal = FPlatformTime::Seconds();
		if (bServer)
		{
			LastServer = LastLocal;
		}
		Ask({ TEXT("status"), bServer ? TEXT("--server") : TEXT("") }, [this](const FHubAnswer& Answer)
		{
			bReading = false;
			// Hub absent ou occupé : le dernier état connu reste affiché.
			if (Answer.bOk)
			{
				ReadState(*Answer.Data);
			}
		});
	}

	void ReadState(const FJsonObject& Data)
	{
		bKnown = true;
		bGit = bTeam = false;
		Changes = Behind = Mine = 0;
		Data.TryGetBoolField(TEXT("git"), bGit);
		Data.TryGetBoolField(TEXT("team"), bTeam);
		Data.TryGetNumberField(TEXT("local_changes"), Changes);
		Data.TryGetNumberField(TEXT("behind"), Behind);
		const TSharedPtr<FJsonObject>* Problem = nullptr;
		bOffline = Data.TryGetObjectField(TEXT("server_error"), Problem);
		ReadBooked(Data);
	}

	void ReadBooked(const FJsonObject& Data)
	{
		const TArray<TSharedPtr<FJsonValue>>* List = nullptr;
		if (!Data.TryGetArrayField(TEXT("reservations"), List))
		{
			return;
		}
		Booked.Reset();
		Mine = 0;
		const FString Root = Repository();
		for (const TSharedPtr<FJsonValue>& Value : *List)
		{
			const TSharedPtr<FJsonObject>* One = nullptr;
			FString Path;
			if (Value->TryGetObject(One) && (*One)->TryGetStringField(TEXT("path"), Path))
			{
				FBooked B;
				(*One)->TryGetStringField(TEXT("owner"), B.Who);
				(*One)->TryGetBoolField(TEXT("mine"), B.bMine);
				Mine += B.bMine;
				Booked.Add(Root / Path, B);
			}
		}
	}

	/** Le dépôt peut être un dossier au-dessus du projet. */
	static FString Repository()
	{
		FString Dir = FPaths::ConvertRelativePathToFull(FPaths::ProjectDir());
		FPaths::NormalizeDirectoryName(Dir);
		for (FString Up = Dir; !Up.IsEmpty(); Up = FPaths::GetPath(Up))
		{
			if (FPaths::DirectoryExists(Up / TEXT(".git")) || FPaths::FileExists(Up / TEXT(".git")))
			{
				return Up;
			}
			if (FPaths::GetPath(Up) == Up)
			{
				break;
			}
		}
		return Dir;
	}

	// ---- Actions ----

	/** Une action à la fois ; l'état est relu à la fin. */
	void Start(const FText& Label, FHubDemand Demand, TFunction<FText(const FJsonObject&)> Success)
	{
		if (!Free())
		{
			return;
		}
		Doing = Label;
		FNotificationInfo Info(Label);
		Info.bFireAndForget = false;
		Info.FadeOutDuration = 0.3f;
		TSharedPtr<SNotificationItem> Item = FSlateNotificationManager::Get().AddNotification(Info);
		if (Item)
		{
			Item->SetCompletionState(SNotificationItem::CS_Pending);
		}
		Ask(MoveTemp(Demand), [this, Item, Success = MoveTemp(Success)](const FHubAnswer& Answer)
		{
			Doing = FText();
			if (Item)
			{
				Item->SetCompletionState(SNotificationItem::CS_None);
				Item->SetExpireDuration(0.0f);
				Item->ExpireAndFadeout();
			}
			if (Answer.bOk)
			{
				ReadBooked(*Answer.Data);
				Notify(Success(*Answer.Data), true);
			}
			else
			{
				Notify(FText::FromString(Answer.Error), false, Answer.Panel);
			}
			Refresh(false);
		});
	}

	void Notify(const FText& Text, bool bOk, const FString& Panel = FString())
	{
		FNotificationInfo Info(Text);
		Info.ExpireDuration = bOk ? 4.0f : 10.0f;
		if (!Panel.IsEmpty())
		{
			Info.HyperlinkText = HUB_TEXT("Continuer dans Git Medulla", "Continue in Git Medulla");
			Info.Hyperlink = FSimpleDelegate::CreateLambda([this, Weak = TWeakPtr<bool>(Alive), Panel]
			{
				if (Weak.IsValid())
				{
					Open(TEXT("--panel ") + Panel);
				}
			});
		}
		if (const TSharedPtr<SNotificationItem> Item = FSlateNotificationManager::Get().AddNotification(Info))
		{
			Item->SetCompletionState(bOk ? SNotificationItem::CS_Success : SNotificationItem::CS_Fail);
		}
	}

	void Open(const FString& Options, const TArray<FString>& Files = {})
	{
		FHubDemand Demand{ TEXT("open"), Options };
		Demand.Files = Files;
		Ask(MoveTemp(Demand), [this](const FHubAnswer& Answer)
		{
			if (!Answer.bOk)
			{
				Notify(FText::FromString(Answer.Error), false);
			}
		});
	}

	void Reserve(const TArray<FString>& Files)
	{
		FHubDemand Demand{ TEXT("lock") };
		Demand.Files = Files;
		const int32 Count = Files.Num();
		Start(HUB_TEXT("Réservation…", "Reserving…"), MoveTemp(Demand), [Count](const FJsonObject&)
		{
			return Count == 1 ? HUB_TEXT("Asset réservé", "Asset reserved") : FText::Format(HUB_TEXT("{0} assets réservés", "{0} assets reserved"), Count);
		});
	}

	void Release(const TArray<FString>& Files)
	{
		FHubDemand Demand{ TEXT("unlock") };
		Demand.Files = Files;
		const int32 Count = Files.Num();
		Start(HUB_TEXT("Libération…", "Releasing…"), MoveTemp(Demand), [Count](const FJsonObject&)
		{
			return Count == 1 ? HUB_TEXT("Asset libéré", "Asset released") : FText::Format(HUB_TEXT("{0} assets libérés", "{0} assets released"), Count);
		});
	}

	/** Enregistrer d'abord : seul ce qui est sur le disque part. */
	void Send()
	{
		bool bNeeded = false;
		if (!Free() || !FEditorFileUtils::SaveDirtyPackages(true, true, true, false, false, true, &bNeeded))
		{
			return;
		}
		const TSharedRef<SWindow> Window = SNew(SWindow)
			.Title(HUB_TEXT("Envoyer", "Send"))
			.SizingRule(ESizingRule::Autosized)
			.SupportsMaximize(false)
			.SupportsMinimize(false);
		const TSharedRef<SMultiLineEditableTextBox> Message = SNew(SMultiLineEditableTextBox)
			.HintText(HUB_TEXT("Qu'as-tu changé ?", "What did you change?"))
			.AutoWrapText(true);
		const TSharedRef<SCheckBox> Free = SNew(SCheckBox)
			.IsChecked(ECheckBoxState::Checked)
			.Visibility(Mine > 0 ? EVisibility::Visible : EVisibility::Collapsed)
			[
				SNew(STextBlock).Text(HUB_TEXT("Libérer ensuite les assets envoyés", "Then release the assets sent"))
			];
		const TWeakPtr<SWindow> Weak = Window;
		const auto Close = [Weak]
		{
			if (const TSharedPtr<SWindow> Open = Weak.Pin())
			{
				Open->RequestDestroyWindow();
			}
		};
		Window->SetContent(
			SNew(SBorder).BorderImage(FAppStyle::GetBrush("ToolPanel.GroupBorder")).Padding(21)
			[
				SNew(SVerticalBox)
				+ SVerticalBox::Slot().AutoHeight()
				[
					SNew(SBox).WidthOverride(420).HeightOverride(89)[Message]
				]
				+ SVerticalBox::Slot().AutoHeight().Padding(0, 13, 0, 0)[Free]
				+ SVerticalBox::Slot().AutoHeight().Padding(0, 21, 0, 0).HAlign(HAlign_Right)
				[
					SNew(SHorizontalBox)
					+ SHorizontalBox::Slot().AutoWidth().Padding(0, 0, 13, 0)
					[
						SNew(SButton).Text(HUB_TEXT("Choisir les fichiers dans Git Medulla", "Choose the files in Git Medulla")).OnClicked_Lambda([this, Close]
						{
							Close();
							Open(TEXT("--panel send"));
							return FReply::Handled();
						})
					]
					+ SHorizontalBox::Slot().AutoWidth()
					[
						SNew(SButton)
						.ButtonStyle(&FAppStyle::Get().GetWidgetStyle<FButtonStyle>("PrimaryButton"))
						.Text(HUB_TEXT("Tout envoyer", "Send everything"))
						.IsEnabled_Lambda([Message] { return !Message->GetText().IsEmptyOrWhitespace(); })
						.OnClicked_Lambda([this, Close, Message, Free]
						{
							FHubDemand Demand{ TEXT("send"), Mine > 0 && Free->IsChecked() ? TEXT("--release") : TEXT("") };
							Demand.Message = Message->GetText().ToString();
							Close();
							Start(HUB_TEXT("Envoi…", "Sending…"), MoveTemp(Demand), &FGitMedullaModule::Sent);
							return FReply::Handled();
						})
					]
				]
			]);
		// Modale : rien ne peut changer entre l'enregistrement et l'envoi.
		FSlateApplication::Get().SetKeyboardFocus(Message);
		FSlateApplication::Get().AddModalWindow(Window, FSlateApplication::Get().GetActiveTopLevelWindow());
	}

	static FText Sent(const FJsonObject& Data)
	{
		int32 Files = 0;
		int32 Released = 0;
		FString Problem;
		Data.TryGetNumberField(TEXT("files"), Files);
		Data.TryGetNumberField(TEXT("released"), Released);
		if (Data.TryGetStringField(TEXT("release_error"), Problem))
		{
			return FText::Format(HUB_TEXT("Envoyé, mais les assets restent réservés : {0}", "Sent, but the assets are still reserved: {0}"), FText::FromString(Problem));
		}
		if (Files == 0)
		{
			return HUB_TEXT("Rien de nouveau à envoyer", "Nothing new to send");
		}
		const FText Main = Files == 1 ? HUB_TEXT("1 fichier envoyé", "1 file sent") : FText::Format(HUB_TEXT("{0} fichiers envoyés", "{0} files sent"), Files);
		return Released == 0 ? Main : FText::Format(HUB_TEXT("{0}, {1} libéré(s)", "{0}, {1} released"), Main, Released);
	}

	// ---- Menus ----

	void Menus()
	{
		FToolMenuOwnerScoped Scope(Owner);
		UToolMenus* All = UToolMenus::Get();
		All->ExtendMenu("LevelEditor.MainMenu")->AddSection("Hub").AddSubMenu("Hub", HUB_TEXT("Git Medulla", "Git Medulla"), HUB_TEXT("Travailler en équipe avec Git Medulla", "Work as a team with Git Medulla"),
			FNewToolMenuDelegate::CreateRaw(this, &FGitMedullaModule::Fill));

		FToolMenuSection& Bar = All->ExtendMenu("LevelEditor.StatusBar.ToolBar")->AddSection("Hub");
		Bar.AddEntry(FToolMenuEntry::InitComboButton(
			"Hub", FUIAction(), FNewToolMenuDelegate::CreateRaw(this, &FGitMedullaModule::Fill),
			TAttribute<FText>::CreateRaw(this, &FGitMedullaModule::Label), TAttribute<FText>::CreateRaw(this, &FGitMedullaModule::Tip),
			FSlateIcon(FAppStyle::GetAppStyleSetName(), "SourceControl.StatusIcon.On")));

		All->ExtendMenu("ContentBrowser.AssetContextMenu")->AddDynamicSection("Hub", FNewToolMenuDelegate::CreateRaw(this, &FGitMedullaModule::FillAsset));
	}

	FText Label() const
	{
		if (!Free())
		{
			return Doing;
		}
		if (!bKnown || !bGit)
		{
			return HUB_TEXT("Git Medulla", "Git Medulla");
		}
		FString Text = TEXT("Git Medulla");
		if (Changes > 0)
		{
			Text += FString::Printf(TEXT("  ↑%d"), Changes);
		}
		if (Behind > 0)
		{
			Text += FString::Printf(TEXT("  ↓%d"), Behind);
		}
		return FText::FromString(Text);
	}

	FText Tip() const
	{
		if (!bKnown)
		{
			return HUB_TEXT("Projet pas encore lu", "Project not read yet");
		}
		if (!bGit)
		{
			return HUB_TEXT("Ce projet n'est pas encore partagé : ouvre Git Medulla pour le préparer", "This project is not shared yet: open Git Medulla to set it up");
		}
		const FText State = FText::Format(HUB_TEXT("Fichiers à envoyer : {0}\nVersions à récupérer : {1}\nAssets réservés par toi : {2}", "Files to send: {0}\nVersions to get: {1}\nAssets you reserved: {2}"), Changes, Behind, Mine);
		return bOffline ? FText::Format(HUB_TEXT("{0}\nServeur injoignable", "{0}\nServer unreachable"), State) : State;
	}

	void Fill(UToolMenu* Menu)
	{
		const FCanExecuteAction Idle = FCanExecuteAction::CreateRaw(this, &FGitMedullaModule::Free);
		FToolMenuSection& Section = Menu->AddSection("HubActions");
		const auto Add = [&Section](FName Name, const FText& Label, const FText& Tip, const TCHAR* Icon, FUIAction Action)
		{
			Section.AddMenuEntry(Name, Label, Tip, FSlateIcon(FAppStyle::GetAppStyleSetName(), Icon), Action);
		};
		Add("Receive", HUB_TEXT("Récupérer", "Get"), HUB_TEXT("Voir les nouveautés dans Git Medulla. Unreal devra être fermé pour les mettre en place.", "See what is new in Git Medulla. Unreal must be closed to put it in place."),
			TEXT("Icons.Import"), FUIAction(FExecuteAction::CreateLambda([this] { Open(TEXT("--panel receive")); })));
		Add("Send", HUB_TEXT("Envoyer…", "Send…"), HUB_TEXT("Enregistrer, puis envoyer les changements à l'équipe", "Save, then send the changes to the team"),
			TEXT("Icons.Export"), FUIAction(FExecuteAction::CreateRaw(this, &FGitMedullaModule::Send), Idle));
		Add("Reserve", HUB_TEXT("Réservations", "Reservations"), HUB_TEXT("Voir qui travaille sur quoi", "See who works on what"),
			TEXT("Icons.Lock"), FUIAction(FExecuteAction::CreateLambda([this] { Open(TEXT("--panel reservations")); })));
		Add("Refresh", HUB_TEXT("Vérifier le serveur", "Check the server"), Tip(),
			TEXT("Icons.Refresh"), FUIAction(FExecuteAction::CreateLambda([this] { Refresh(true); }), Idle));
		Add("Open", HUB_TEXT("Ouvrir Git Medulla", "Open Git Medulla"), HUB_TEXT("Aller sur la page de ce projet", "Go to this project's page"),
			TEXT("Icons.OpenInBrowser"), FUIAction(FExecuteAction::CreateLambda([this] { Open(TEXT("")); })));
	}

	void FillAsset(UToolMenu* Menu)
	{
		const UContentBrowserAssetContextMenuContext* Context = Menu->FindContext<UContentBrowserAssetContextMenuContext>();
		if (!Context || Context->SelectedAssets.IsEmpty())
		{
			return;
		}
		TArray<FString> ToReserve;
		TArray<FString> ToRelease;
		TArray<FString> Others;
		bool bUnsaved = false;
		const FString Content = FPaths::ConvertRelativePathToFull(FPaths::ProjectDir());
		for (const FAssetData& Asset : Context->SelectedAssets)
		{
			FString File;
			if (!FPackageName::DoesPackageExist(Asset.PackageName.ToString(), &File))
			{
				continue;
			}
			File = FPaths::ConvertRelativePathToFull(File);
			// Les assets du moteur ne sont pas ceux de l'équipe.
			if (!FPaths::IsUnderDirectory(File, Content))
			{
				continue;
			}
			const FBooked* B = Booked.Find(File);
			if (!B)
			{
				ToReserve.AddUnique(File);
			}
			else if (B->bMine)
			{
				ToRelease.AddUnique(File);
				const UPackage* Package = FindPackage(nullptr, *Asset.PackageName.ToString());
				bUnsaved |= Package && Package->IsDirty();
			}
			else
			{
				Others.AddUnique(B->Who);
			}
		}
		FToolMenuSection& Section = Menu->AddSection("Hub", HUB_TEXT("Git Medulla", "Git Medulla"));
		const FCanExecuteAction Idle = FCanExecuteAction::CreateRaw(this, &FGitMedullaModule::Free);
		const auto Icon = [](const TCHAR* Name) { return FSlateIcon(FAppStyle::GetAppStyleSetName(), Name); };
		if (bTeam && !ToReserve.IsEmpty())
		{
			Section.AddMenuEntry("HubReserve", HUB_TEXT("Réserver", "Reserve"), HUB_TEXT("Personne d'autre ne pourra modifier cet asset", "Nobody else will be able to change this asset"), Icon(TEXT("Icons.Lock")),
				FUIAction(FExecuteAction::CreateLambda([this, ToReserve] { Reserve(ToReserve); }), Idle));
		}
		if (!ToRelease.IsEmpty())
		{
			const FText Tip = bUnsaved ? HUB_TEXT("Enregistre et envoie tes changements d'abord", "Save and send your changes first") : HUB_TEXT("L'équipe pourra le réserver à son tour", "The team can then reserve it");
			Section.AddMenuEntry("HubRelease", HUB_TEXT("Libérer", "Release"), Tip, Icon(TEXT("Icons.Unlock")),
				FUIAction(FExecuteAction::CreateLambda([this, ToRelease] { Release(ToRelease); }), FCanExecuteAction::CreateLambda([this, bUnsaved] { return Free() && !bUnsaved; })));
		}
		if (!Others.IsEmpty())
		{
			Section.AddMenuEntry("HubTaken", FText::Format(HUB_TEXT("Réservé par {0}", "Reserved by {0}"), FText::FromString(FString::Join(Others, TEXT(", ")))), HUB_TEXT("Voir les réservations dans Git Medulla", "See the reservations in Git Medulla"), Icon(TEXT("Icons.Lock")),
				FUIAction(FExecuteAction::CreateLambda([this] { Open(TEXT("--panel reservations")); })));
		}
		if (Context->SelectedAssets.Num() == 1)
		{
			const FString Name = Context->SelectedAssets[0].AssetName.ToString();
			Section.AddMenuEntry("HubDocumentation", HUB_TEXT("Ouvrir la documentation", "Open the documentation"), HUB_TEXT("Le document du projet qui porte le nom de l'asset, sinon tous les documents", "The project document named like the asset, or all documents"), Icon(TEXT("Icons.Documentation")),
				FUIAction(FExecuteAction::CreateLambda([this, Name] { Open(FString::Printf(TEXT("--documentation \"%s\""), *Name)); })));
		}
	}
};

IMPLEMENT_MODULE(FGitMedullaModule, GitMedulla)
